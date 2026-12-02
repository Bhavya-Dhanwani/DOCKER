//! The cluster pulls this engine's own images, as in Docker Desktop: a read-only registry that the nodes' containerd
//! asks first for `docker.io` names. It answers only for images made here (built, tagged from a build); for anything
//! else it says "not found" and containerd goes on to Docker Hub. So `imagePullPolicy: Always` and untagged images
//! work, and a rebuild is what the next pod gets.
//!
//! Every request needs a node's password (made by the node, kept in its own files): traffic from a pod reaches us
//! with the node's address, and a pod must not be able to read the images on this machine.
use docker_core::{networks, registry};
use docker_image::{Reference, Store};
use std::{
    error::Error,
    fs,
    io::{self, BufRead, BufReader, Read, Write},
    net::{SocketAddr, TcpListener, TcpStream},
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    thread,
    time::Duration,
};

type Res<T = ()> = Result<T, Box<dyn Error>>;

/// Where the nodes reach it: this port on their network's gateway.
pub const PORT: u16 = 5757;
const MANIFEST: &str = "application/vnd.oci.image.manifest.v1+json";

#[derive(Debug, PartialEq)]
enum Wanted {
    Ping,
    /// (image name as the engine knows it, tag or `sha256:...`)
    Manifest(String, String),
    /// hex of a blob
    Blob(String),
}

fn hex(s: &str) -> Option<&str> {
    s.strip_prefix("sha256:").filter(|h| h.len() == 64 && h.bytes().all(|b| b.is_ascii_hexdigit()))
}

/// What a registry request path asks for.
fn route(path: &str) -> Option<Wanted> {
    let path = path.split('?').next()?;
    let rest = path.strip_prefix("/v2/")?;
    if rest.is_empty() {
        return Some(Wanted::Ping);
    }
    if let Some((repo, reference)) = rest.rsplit_once("/manifests/") {
        // Docker Hub's official images are `library/x`; the engine calls them `x`
        let name = repo.strip_prefix("library/").unwrap_or(repo);
        let fine = !name.contains("..") && (hex(reference).is_some() || reference.bytes().all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b)));
        return fine.then(|| Wanted::Manifest(name.to_string(), reference.to_string()));
    }
    let (_, digest) = rest.rsplit_once("/blobs/")?;
    hex(digest).map(|h| Wanted::Blob(h.to_string()))
}

/// `Basic base64("sasta:<password>")` of a node.
pub fn credential(password: &str) -> String {
    format!("Basic {}", docker_image::base64_encode(format!("sasta:{password}").as_bytes()))
}

struct Shared {
    allowed: Box<dyn Fn(&str) -> bool + Send + Sync>,
    dir: PathBuf,
    /// One image is packed at a time (containerd asks for the same one several times at once).
    packing: Mutex<()>,
}

fn reply(out: &mut impl Write, status: &str, headers: &str, length: u64) -> io::Result<()> {
    write!(out, "HTTP/1.1 {status}\r\nContent-Length: {length}\r\n{headers}Connection: close\r\n\r\n")
}

fn not_found(out: &mut impl Write) -> io::Result<()> {
    reply(out, "404 Not Found", "", 0)
}

/// The manifest of `name:reference`, if it is an image made here.
fn manifest(shared: &Shared, name: &str, reference: &str) -> Res<Option<(Vec<u8>, String)>> {
    if let Some(h) = hex(reference) {
        // asked again by digest: something we handed out before
        let bytes = fs::read(shared.dir.join("sha256").join(h)).ok();
        return Ok(bytes.map(|b| (b, reference.to_string())));
    }
    let store = Store::open(registry::data_dir().join("store"));
    let r = Reference::parse(&format!("{name}:{reference}"))?;
    if !docker_image::is_local(&store, &r) {
        return Ok(None);
    }
    let _one = shared.packing.lock().map_err(|_| "packing lock")?;
    let s = docker_image::export(&store, &r, &shared.dir)?;
    Ok(Some((s.manifest, s.digest)))
}

fn answer(shared: &Shared, stream: TcpStream) -> Res {
    stream.set_read_timeout(Some(Duration::from_secs(30)))?;
    let mut lines = BufReader::new(stream.try_clone()?).take(16 * 1024);
    let mut first = String::new();
    lines.read_line(&mut first)?;
    let mut words = first.split_whitespace();
    let (method, path) = (words.next().unwrap_or(""), words.next().unwrap_or(""));
    let mut authorization = String::new();
    loop {
        let mut header = String::new();
        if lines.read_line(&mut header)? == 0 || header.trim().is_empty() {
            break;
        }
        if let Some((name, value)) = header.split_once(':')
            && name.eq_ignore_ascii_case("authorization")
        {
            authorization = value.trim().to_string();
        }
    }
    let mut out = stream;
    if !(shared.allowed)(&authorization) {
        reply(&mut out, "401 Unauthorized", "WWW-Authenticate: Basic realm=\"sasta\"\r\n", 0)?;
        return Ok(());
    }
    if method != "GET" && method != "HEAD" {
        reply(&mut out, "405 Method Not Allowed", "", 0)?;
        return Ok(());
    }
    let body = method == "GET";
    match route(path) {
        Some(Wanted::Ping) => reply(&mut out, "200 OK", "", 0)?,
        Some(Wanted::Manifest(name, reference)) => match manifest(shared, &name, &reference) {
            Ok(Some((bytes, digest))) => {
                reply(&mut out, "200 OK", &format!("Content-Type: {MANIFEST}\r\nDocker-Content-Digest: {digest}\r\n"), bytes.len() as u64)?;
                if body {
                    out.write_all(&bytes)?;
                }
            }
            Ok(None) => not_found(&mut out)?,
            Err(e) => {
                println!("cannot share {name}:{reference}: {e}");
                not_found(&mut out)?;
            }
        },
        Some(Wanted::Blob(h)) => match fs::File::open(shared.dir.join("sha256").join(&h)) {
            Ok(mut f) => {
                let length = f.metadata()?.len();
                reply(&mut out, "200 OK", &format!("Content-Type: application/octet-stream\r\nDocker-Content-Digest: sha256:{h}\r\n"), length)?;
                if body {
                    io::copy(&mut f, &mut out)?;
                }
            }
            Err(_) => not_found(&mut out)?,
        },
        None => not_found(&mut out)?,
    }
    out.flush()?;
    Ok(())
}

/// Serve in the background for as long as the process lives. `allowed` judges the `Authorization` header.
pub fn start(network: &str, dir: &Path, allowed: impl Fn(&str) -> bool + Send + Sync + 'static) {
    let address = SocketAddr::from((networks::subnet_of(Some(network)).gateway(), PORT));
    let shared = Arc::new(Shared { allowed: Box::new(allowed), dir: dir.to_path_buf(), packing: Mutex::new(()) });
    thread::spawn(move || {
        // the bridge (and with it the address) exists once a node runs
        let listener = loop {
            match TcpListener::bind(address) {
                Ok(l) => break l,
                Err(_) => thread::sleep(Duration::from_secs(1)),
            }
        };
        println!("sharing local images with the cluster on {address}");
        for stream in listener.incoming().flatten() {
            let shared = shared.clone();
            thread::spawn(move || {
                if let Err(e) = answer(&shared, stream) {
                    println!("image request failed: {e}");
                }
            });
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nothing_is_served_without_a_node_password() {
        let ask = |header: &str| {
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            let to = listener.local_addr().unwrap();
            let want = credential("s3cret");
            let shared = Arc::new(Shared { allowed: Box::new(move |a| a == want), dir: PathBuf::new(), packing: Mutex::new(()) });
            let t = thread::spawn(move || answer(&shared, listener.accept().unwrap().0).unwrap());
            let mut c = TcpStream::connect(to).unwrap();
            write!(c, "GET /v2/ HTTP/1.1\r\n{header}\r\n").unwrap();
            let mut reply = String::new();
            c.read_to_string(&mut reply).unwrap();
            t.join().unwrap();
            reply
        };
        assert!(ask("").starts_with("HTTP/1.1 401") && ask("Authorization: Basic bm9wZQ==\r\n").starts_with("HTTP/1.1 401"));
        assert!(ask(&format!("authorization: {}\r\n", credential("s3cret"))).starts_with("HTTP/1.1 200"));
    }

    #[test]
    fn registry_paths_are_understood_and_nothing_escapes() {
        let d = format!("sha256:{}", "a".repeat(64));
        assert_eq!(route("/v2/"), Some(Wanted::Ping));
        assert_eq!(route("/v2/library/express-image/manifests/latest?ns=docker.io"), Some(Wanted::Manifest("express-image".into(), "latest".into())));
        assert_eq!(route(&format!("/v2/me/app/manifests/{d}")), Some(Wanted::Manifest("me/app".into(), d.clone())));
        assert_eq!(route(&format!("/v2/library/x/blobs/{d}")), Some(Wanted::Blob("a".repeat(64))));
        for bad in ["/", "/v2/x/blobs/sha256:../../etc/passwd", "/v2/x/blobs/sha256:ab", "/v2/../x/manifests/latest", "/v2/x/manifests/a/b"] {
            assert_eq!(route(bad), None, "{bad}");
        }
    }
}
