//! Services on localhost, as in Docker Desktop: a `LoadBalancer` or `NodePort` service answers on 127.0.0.1 without
//! publishing anything by hand. A small background process beside the engine (Linux) asks the API server for the
//! services every few seconds and forwards their TCP ports to the cluster's first node.
use docker_core::registry;
use serde_json::Value;
use std::{
    collections::{BTreeMap, HashSet},
    error::Error,
    fs, io,
    net::{IpAddr, Ipv4Addr, Shutdown, SocketAddr, TcpListener, TcpStream},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU16, Ordering},
    },
    thread,
    time::Duration,
};

type Res<T = ()> = Result<T, Box<dyn Error>>;

const EVERY: Duration = Duration::from_secs(3);

fn dir() -> PathBuf {
    registry::data_dir().join("kubernetes")
}

/// Is the forwarder process already there?
fn running() -> bool {
    let pid = fs::read_to_string(dir().join("proxy.pid")).unwrap_or_default();
    fs::read(format!("/proc/{}/cmdline", pid.trim())).is_ok_and(|c| String::from_utf8_lossy(&c).contains("__proxy-run"))
}

/// Start the forwarder in the background (a no-op if it runs already).
pub fn start() -> Res {
    if running() {
        return Ok(());
    }
    fs::create_dir_all(dir())?;
    let log = fs::File::create(dir().join("proxy.log"))?;
    let mut c = Command::new(std::env::current_exe()?);
    c.args(["kubernetes", "__proxy-run"]).stdin(Stdio::null()).stdout(log.try_clone()?).stderr(log);
    #[cfg(unix)]
    unsafe {
        use std::os::unix::process::CommandExt;
        c.pre_exec(|| {
            libc::setsid(); // survive the terminal, like `run -d`
            Ok(())
        });
    }
    let child = c.spawn()?;
    fs::write(dir().join("proxy.pid"), child.id().to_string())?;
    Ok(())
}

/// host port -> the node port behind it. A LoadBalancer also answers on its own service port.
fn wanted(services: &Value) -> BTreeMap<u16, u16> {
    let mut map = BTreeMap::new();
    let mut balanced = vec![];
    for s in services["items"].as_array().into_iter().flatten() {
        let kind = s["spec"]["type"].as_str().unwrap_or("");
        if kind != "LoadBalancer" && kind != "NodePort" {
            continue;
        }
        for p in s["spec"]["ports"].as_array().into_iter().flatten() {
            let port = |k: &str| p[k].as_u64().and_then(|n| u16::try_from(n).ok());
            let (Some(node), "TCP") = (port("nodePort"), p["protocol"].as_str().unwrap_or("TCP")) else { continue };
            map.insert(node, node);
            if kind == "LoadBalancer"
                && let Some(own) = port("port")
            {
                balanced.push((own, node));
            }
        }
    }
    for (own, node) in balanced {
        map.entry(own).or_insert(node);
    }
    map
}

/// The client certificate of the cluster's admin, as files for curl.
fn certificates(config: &str) -> Res<[PathBuf; 3]> {
    let v: serde_yaml::Value = serde_yaml::from_str(config)?;
    let fields = [
        ("ca.crt", &v["clusters"][0]["cluster"]["certificate-authority-data"]),
        ("client.crt", &v["users"][0]["user"]["client-certificate-data"]),
        ("client.key", &v["users"][0]["user"]["client-key-data"]),
    ];
    let mut out = vec![];
    for (name, value) in fields {
        let bytes = value.as_str().and_then(docker_image::base64_decode).ok_or("the cluster's kubeconfig has no certificates")?;
        let path = dir().join(name);
        write_private(&path, &bytes)?;
        out.push(path);
    }
    out.try_into().map_err(|_| "certificates".into())
}

fn write_private(path: &Path, bytes: &[u8]) -> Res {
    let mut o = fs::OpenOptions::new();
    o.write(true).create(true).truncate(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut o, 0o600);
    io::Write::write_all(&mut o.open(path)?, bytes)?;
    Ok(())
}

fn services(ip: &str, certs: &[PathBuf; 3]) -> Option<Value> {
    let out = Command::new("curl")
        .args(["-sSf", "--max-time", "10", "--cacert"])
        .arg(&certs[0])
        .arg("--cert")
        .arg(&certs[1])
        .arg("--key")
        .arg(&certs[2])
        .arg(format!("https://{ip}:6443/api/v1/services"))
        .stderr(Stdio::null())
        .output()
        .ok()?;
    out.status.success().then(|| serde_json::from_slice(&out.stdout).ok()).flatten()
}

struct Forward {
    port: u16,
    node: Arc<AtomicU16>,
    stop: Arc<AtomicBool>,
    thread: thread::JoinHandle<()>,
}

impl Forward {
    fn open(port: u16, node: u16, ip: Arc<std::sync::Mutex<IpAddr>>) -> io::Result<Forward> {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, port))?;
        let (node, stop) = (Arc::new(AtomicU16::new(node)), Arc::new(AtomicBool::new(false)));
        let (n, s) = (node.clone(), stop.clone());
        let thread = thread::spawn(move || {
            for conn in listener.incoming() {
                if s.load(Ordering::Relaxed) {
                    break;
                }
                let Ok(conn) = conn else {
                    thread::sleep(Duration::from_millis(100));
                    continue;
                };
                let to = SocketAddr::new(ip.lock().map(|i| *i).unwrap_or(IpAddr::V4(Ipv4Addr::LOCALHOST)), n.load(Ordering::Relaxed));
                thread::spawn(move || pipe(conn, to));
            }
        });
        Ok(Forward { port, node, stop, thread })
    }

    /// Stop listening and free the port.
    fn close(self) {
        self.stop.store(true, Ordering::Relaxed);
        let _ = TcpStream::connect((Ipv4Addr::LOCALHOST, self.port)); // wake the blocked accept
        let _ = self.thread.join();
    }
}

fn pipe(client: TcpStream, to: SocketAddr) {
    let Ok(server) = TcpStream::connect_timeout(&to, Duration::from_secs(5)) else { return };
    let (Ok(mut c2), Ok(mut s2)) = (client.try_clone(), server.try_clone()) else { return };
    let (mut client, mut server) = (client, server);
    let up = thread::spawn(move || {
        let _ = io::copy(&mut c2, &mut s2);
        let _ = s2.shutdown(Shutdown::Write);
    });
    let _ = io::copy(&mut server, &mut client);
    let _ = client.shutdown(Shutdown::Write);
    let _ = up.join();
}

/// The forwarder itself: lives as long as the cluster's first node does.
pub fn serve(node_name: &str, kubeconfig: impl Fn() -> Res<String>) -> Res {
    let ip = Arc::new(std::sync::Mutex::new(IpAddr::V4(Ipv4Addr::LOCALHOST)));
    let mut open: Vec<Forward> = vec![];
    let mut busy: HashSet<u16> = HashSet::new(); // ports somebody else holds: say so once
    let mut certs = None;
    let mut missing = 0;
    while missing < 3 {
        let node = registry::find(node_name).ok().filter(|e| e.running());
        let Some(address) = node.and_then(|e| e.ip) else {
            missing += 1;
            thread::sleep(EVERY);
            continue;
        };
        missing = 0;
        if let (Ok(a), Ok(mut slot)) = (address.parse(), ip.lock()) {
            *slot = a;
        }
        if certs.is_none() {
            certs = kubeconfig().and_then(|c| certificates(&c)).ok();
        }
        match certs.as_ref().map(|c| services(&address, c)) {
            Some(Some(list)) => {
                let want = wanted(&list);
                let mut keep = vec![];
                for f in open.drain(..) {
                    match want.get(&f.port) {
                        Some(&n) => {
                            f.node.store(n, Ordering::Relaxed);
                            keep.push(f);
                        }
                        None => f.close(),
                    }
                }
                open = keep;
                busy.retain(|p| want.contains_key(p));
                for (&port, &n) in &want {
                    if open.iter().any(|f| f.port == port) {
                        continue;
                    }
                    match Forward::open(port, n, ip.clone()) {
                        Ok(f) => {
                            busy.remove(&port);
                            println!("127.0.0.1:{port} -> node port {n}");
                            open.push(f);
                        }
                        Err(e) if busy.insert(port) => println!("cannot forward port {port}: {e}"),
                        Err(_) => {}
                    }
                }
            }
            Some(None) => certs = None, // the API server is restarting, or the cluster was recreated
            None => {}
        }
        thread::sleep(EVERY);
    }
    for f in open {
        f.close();
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn load_balancers_get_their_own_port_and_node_ports_theirs() {
        let v = serde_json::json!({ "items": [
            { "spec": { "type": "ClusterIP", "ports": [{ "port": 443 }] } },
            { "spec": { "type": "LoadBalancer", "ports": [{ "port": 8080, "nodePort": 31000, "protocol": "TCP" }, { "port": 53, "nodePort": 31001, "protocol": "UDP" }] } },
            { "spec": { "type": "NodePort", "ports": [{ "port": 80, "nodePort": 30080 }] } },
        ]});
        assert_eq!(wanted(&v).into_iter().collect::<Vec<_>>(), [(8080, 31000), (30080, 30080), (31000, 31000)]);
    }

    #[test]
    fn a_closed_forward_frees_its_port() {
        let echo = TcpListener::bind("127.0.0.1:0").unwrap();
        let node = echo.local_addr().unwrap().port();
        thread::spawn(move || {
            for mut c in echo.incoming().flatten() {
                let mut r = c.try_clone().unwrap();
                let _ = io::copy(&mut r, &mut c);
            }
        });
        let free = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
        let f = Forward::open(free, node, Arc::new(std::sync::Mutex::new(IpAddr::V4(Ipv4Addr::LOCALHOST)))).unwrap();
        let mut c = TcpStream::connect(("127.0.0.1", free)).unwrap();
        io::Write::write_all(&mut c, b"ping").unwrap();
        c.shutdown(Shutdown::Write).unwrap();
        let mut back = String::new();
        io::Read::read_to_string(&mut c, &mut back).unwrap();
        assert_eq!(back, "ping");
        f.close();
        TcpListener::bind(("127.0.0.1", free)).unwrap();
    }
}
