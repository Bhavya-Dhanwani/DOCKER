//! What `docker try` does with a stranger's compose file: fill in every variable, look for anything that reaches outside
//! the project's folder, and rewrite it so that it cannot replace your containers or open ports to your network.
//! (Child module of `compose`: it uses the loader from there.)
use super::*;

pub struct Sandboxed {
    /// The compose file to run. Nothing in it is a variable any more, so what was checked is what runs.
    pub text: String,
    /// What it asks for that a container normally does not get.
    pub risks: Vec<String>,
    /// (service, port on this computer, port in the container), TCP only
    pub ports: Vec<(String, u16, u16)>,
    /// ports that were taken: (wanted, got)
    pub moved: Vec<(u16, u16)>,
}

pub struct Wishes<'a> {
    pub env: &'a [(String, String)],
    /// `-p`: (port on this computer, port in the container)
    pub ports: &'a [(u16, u16)],
    /// Ports of other projects, which may be stopped or still starting.
    pub reserved: Vec<u16>,
    /// It goes away again: nothing may bring it back after a restart.
    pub temporary: bool,
}

/// Does `path` (seen from `dir`) end up inside `root`, links followed?
fn inside(root: &Path, dir: &Path, path: &str) -> bool {
    if path.starts_with('~') || path.contains(['$', '\\']) || (path.len() > 1 && path.as_bytes()[1] == b':') {
        return false;
    }
    let mut full = dir.to_path_buf();
    for c in Path::new(path).components() {
        match c {
            std::path::Component::CurDir => {}
            std::path::Component::Normal(n) => full.push(n),
            std::path::Component::ParentDir => {
                full.pop();
            }
            _ => return false,
        }
        // the part that exists may be a link
        if let Ok(real) = fs::canonicalize(&full)
            && !real.starts_with(root)
        {
            return false;
        }
    }
    full.starts_with(root)
}

/// A port nobody listens on, from `want` up.
fn free_port(want: u16, taken: &[u16]) -> u16 {
    let busy = |p: u16| {
        taken.contains(&p)
            || std::net::TcpListener::bind(("127.0.0.1", p)).is_err()
            // WSL's and Docker's forwarders do not always block a second listener on Windows
            || std::net::TcpStream::connect_timeout(&([127, 0, 0, 1], p).into(), Duration::from_millis(150)).is_ok()
    };
    // a system port may be refused to a normal user: 80 becomes 8080
    let from = if want < 1024 && busy(want) { want.saturating_add(8000) } else { want };
    (from..=u16::MAX).find(|p| !busy(*p)).unwrap_or(want)
}

fn risks(p: &Project, root: &Path) -> Vec<String> {
    let mut found = vec![];
    for (name, s) in &p.file.services {
        let mut add = |what: String| found.push(format!("{name}: {what}"));
        if s.privileged {
            add("full control over the engine's system (privileged)".into());
        }
        // the ones every container has anyway
        const NORMAL: [&str; 14] = ["CHOWN", "DAC_OVERRIDE", "FSETID", "FOWNER", "MKNOD", "NET_RAW", "SETGID", "SETUID", "SETFCAP", "SETPCAP", "NET_BIND_SERVICE", "SYS_CHROOT", "KILL", "AUDIT_WRITE"];
        for c in s.cap_add.iter().filter(|c| !NORMAL.contains(&c.to_uppercase().trim_start_matches("CAP_"))) {
            add(format!("the extra system right {c}"));
        }
        for o in s.security_opt.iter().filter(|o| o.contains("unconfined") || o.contains("disable")) {
            add(format!("a protection switched off ({o})"));
        }
        for (k, v) in &s.extra {
            let host = scalar(v).is_some_and(|v| v == "host");
            if k == "devices" || (host && ["network_mode", "pid", "ipc", "userns_mode", "uts", "cgroup"].contains(&k.as_str())) {
                add(format!("{k}: {}", scalar(v).unwrap_or_else(|| "devices of this computer".into())));
            }
        }
        for v in &s.volumes {
            let Ok(v) = volume_str(v) else { continue };
            let Some((src, _)) = v.split_once(':') else { continue };
            // the clock settings
            if ["/etc/localtime", "/etc/timezone"].contains(&src) || (docker_core::cli::is_volume_name(src) && src.len() > 1) {
                continue;
            }
            // one letter is a Windows drive
            if src.len() == 1 && src != "." || !inside(root, &p.dir, src) {
                add(if src.contains("docker.sock") { "control over all your containers (docker.sock)".into() } else { format!("the folder {src:?} of this computer") });
            }
        }
        for (f, _) in s.env_file.as_ref().map(env_files).unwrap_or_default() {
            if !inside(root, &p.dir, &f) {
                add(format!("the file {f:?} of this computer"));
            }
        }
        if let Some(b) = &s.build {
            let context = scalar(b).or_else(|| b.get("context").and_then(scalar)).unwrap_or_else(|| ".".into());
            let file = b.get("dockerfile").and_then(scalar).unwrap_or_else(|| "Dockerfile".into());
            if context.contains("://") || context.starts_with("git@") {
                add(format!("a build from another address ({context}), which is not supported"));
            } else if !inside(root, &p.dir, &context) || !inside(root, &p.dir.join(&context), &file) {
                add(format!("a build from {context:?}, outside the project"));
            }
        }
    }
    for (kind, list) in [("secret", &p.file.secrets), ("config", &p.file.configs)] {
        for (name, f) in list.iter().filter_map(|(n, d)| Some((n, d.get("file").and_then(scalar)?))) {
            if !inside(root, &p.dir, &f) {
                found.push(format!("{kind} {name}: the file {f:?} of this computer"));
            }
        }
    }
    found
}

/// `root`: the downloaded project; `file`: its compose file.
pub fn sandbox(root: &Path, file: &Path, w: &Wishes) -> Res<Sandboxed> {
    let root = fs::canonicalize(root)?;
    let args = ComposeArgs { file: Some(file.to_string_lossy().into_owned()), project: Some("try".into()), opts: Default::default(), sub: ComposeSub::Config };
    let p = load(&args)?;
    let risks = risks(&p, &root);
    let mut ports = vec![];
    let mut moved = vec![];
    let mut taken = w.reserved.clone();
    let mut doc = p.raw.clone();
    let on = |s: &Service| s.profiles.is_empty();
    // -p for a project of several parts goes to the one that uses this port already, else to the first that is built
    let owner = |c: u16| {
        let has = |s: &Service| s.ports.iter().filter_map(|v| port(v).ok()).flatten().any(|x| x.container == c);
        let all = || p.file.services.iter().filter(|(_, s)| on(s));
        all().find(|(_, s)| has(s)).or_else(|| all().find(|(_, s)| s.build.is_some())).or_else(|| all().next()).map(|(n, _)| n.clone())
    };
    for (name, s) in p.file.services.iter().filter(|(_, s)| on(s)) {
        let y = |t: &str| Value::String(t.into());
        let Some(m) = doc.get_mut("services").and_then(|x| x.get_mut(name)).and_then(Value::as_mapping_mut) else { continue };
        // --- a fixed name could replace a container of yours: it becomes a name inside the project's own network
        let mut aliases: Vec<Value> = s.container_name.iter().map(|n| y(n)).collect();
        if let Some(Value::Mapping(nets)) = &s.networks {
            aliases.extend(nets.values().filter_map(|n| n.get("aliases")).flat_map(string_list).map(Value::String));
        }
        m.remove("container_name");
        m.remove("networks");
        if !aliases.is_empty() {
            let inner = serde_yaml::Mapping::from_iter([(y("aliases"), Value::Sequence(aliases))]);
            m.insert(y("networks"), Value::Mapping([(y("default"), Value::Mapping(inner))].into_iter().collect()));
        }
        if w.temporary {
            m.remove("restart");
        }
        // --- ports: on this computer only, and never one that is in use
        let mut list: Vec<Port> = s.ports.iter().map(port).collect::<Res<Vec<_>>>()?.into_iter().flatten().collect();
        for (host, container) in w.ports.iter().filter(|(_, c)| owner(*c).as_ref() == Some(name)) {
            list.retain(|x| x.container != *container);
            list.push(Port { host_ip: None, host: *host, container: *container, udp: false });
        }
        let mut out = vec![];
        for x in list {
            let host = if x.udp { x.host } else { free_port(x.host, &taken) };
            if !x.udp {
                taken.push(host);
                ports.push((name.clone(), host, x.container));
                if host != x.host {
                    moved.push((x.host, host));
                }
            }
            out.push(Value::String(format!("127.0.0.1:{host}:{}{}", x.container, if x.udp { "/udp" } else { "" })));
        }
        m.remove("ports");
        if !out.is_empty() {
            m.insert(y("ports"), Value::Sequence(out));
        }
        // --- -e: for the project's own programs (a database's image next to it is not meant)
        if !w.env.is_empty() && (s.build.is_some() || !p.file.services.values().any(|s| s.build.is_some())) {
            let mut env = s.environment.as_ref().map(environment).unwrap_or_default();
            env.retain(|e| !w.env.iter().any(|(k, _)| e.split('=').next() == Some(k)));
            env.extend(w.env.iter().map(|(k, v)| format!("{k}={v}")));
            m.insert(y("environment"), Value::Sequence(env.into_iter().map(Value::String).collect()));
        }
    }
    if let Some(top) = doc.as_mapping_mut() {
        top.remove("networks");
        top.remove("name");
        top.remove("version");
    }
    // the values are final: a `$` left in them is a plain one
    let text = serde_yaml::to_string(&doc)?.replace('$', "$$");
    Ok(Sandboxed { text, risks, ports, moved })
}

/// The `env_file:`s of a compose file that are not there, as full paths.
pub fn missing_env_files(file: &Path) -> Vec<PathBuf> {
    let args = ComposeArgs { file: Some(file.to_string_lossy().into_owned()), project: Some("try".into()), opts: Default::default(), sub: ComposeSub::Config };
    let Ok(p) = load(&args) else { return vec![] };
    let all = p.file.services.values().filter_map(|s| s.env_file.as_ref()).flat_map(env_files).map(|(f, _)| f);
    all.filter(|f| !Path::new(f).is_absolute() && !f.contains("..")).map(|f| clean_join(&p.dir, Path::new(&f))).filter(|f| !f.exists()).collect()
}

/// Does it only start databases, with nothing that is built?
pub fn only_databases(file: &Path) -> bool {
    let args = ComposeArgs { file: Some(file.to_string_lossy().into_owned()), project: Some("try".into()), opts: Default::default(), sub: ComposeSub::Config };
    const HELPERS: [&str; 16] = ["postgres", "mysql", "mariadb", "mongo", "redis", "valkey", "memcached", "elasticsearch", "rabbitmq", "adminer", "pgadmin", "mongo-express", "phpmyadmin", "mailhog", "mailpit", "minio"];
    load(&args).is_ok_and(|p| {
        p.file.services.values().all(|s| s.build.is_none() && s.image.as_ref().is_some_and(|i| {
            let name = i.rsplit('/').next().unwrap_or(i).split([':', '@']).next().unwrap_or("");
            HELPERS.iter().any(|h| name == *h || name.starts_with(&format!("{h}4")) || name == "pgvector" || name == "postgis")
        }))
    })
}

#[cfg(test)]
mod try_tests {
    use super::*;

    fn check(yaml: &str) -> Sandboxed {
        use std::sync::atomic::{AtomicU32, Ordering};
        static N: AtomicU32 = AtomicU32::new(0);
        let d = std::env::temp_dir().join(format!("sasta-try-{}-{}", std::process::id(), N.fetch_add(1, Ordering::Relaxed)));
        fs::create_dir_all(d.join("p/data")).unwrap();
        fs::write(d.join("p/compose.yaml"), yaml).unwrap();
        fs::write(d.join("p/.env"), "WHERE=/\nNAME=x\n").unwrap();
        let r = sandbox(&d.join("p"), &d.join("p/compose.yaml"), &Wishes { env: &[("KEY".into(), "a$b".into())], ports: &[], reserved: vec![47312], temporary: true }).unwrap();
        fs::remove_dir_all(&d).unwrap();
        r
    }

    #[test]
    fn a_normal_project_has_no_risks() {
        let r = check("services:\n  web:\n    build: .\n    container_name: my-web\n    restart: always\n    ports: ['47311:80', '47312:81']\n    volumes: ['./data:/data', 'files:/files', '/etc/localtime:/etc/localtime:ro', '/app/node_modules']\n    networks: [front, back]\n    environment: {PRICE: '5$$', KEY: old}\n  db: {image: postgres}\nvolumes: {files: {}}\nnetworks: {front: {}, back: {}}\n");
        assert!(r.risks.is_empty(), "{:?}", r.risks);
        assert_eq!(r.ports, [("web".to_string(), 47311, 80), ("web".to_string(), 47313, 81)]);
        assert_eq!(r.moved, [(47312, 47313)]);
        let v: Value = serde_yaml::from_str(&r.text).unwrap();
        let web = &v["services"]["web"];
        assert!(web.get("container_name").is_none() && web.get("restart").is_none() && v.get("networks").is_none());
        assert_eq!(web["networks"]["default"]["aliases"][0], "my-web");
        assert_eq!(web["ports"][0], "127.0.0.1:47311:80");
        assert_eq!(web["environment"][0], "PRICE=5$$");
        assert_eq!(web["environment"][1], "KEY=a$$b");
        assert!(v["services"]["db"].get("environment").is_none());
    }

    #[test]
    fn everything_that_reaches_outside_is_named() {
        for bad in [
            "volumes: ['/:/host']",
            "volumes: ['../../:/x']",
            "volumes: ['./data/../../..:/x']",
            "volumes: ['~/.ssh:/x']",
            "volumes: ['${WHERE}:/x']",
            "volumes: ['C:/Users:/x']",
            "volumes: ['C:\\Users:/x']",
            "volumes: ['/var/run/docker.sock:/var/run/docker.sock']",
            "volumes: [{type: bind, source: /etc, target: /x}]",
            "privileged: true",
            "cap_add: [SYS_ADMIN]",
            "security_opt: ['seccomp:unconfined']",
            "network_mode: host",
            "pid: host",
            "devices: ['/dev/sda:/dev/sda']",
            "env_file: ../../secret",
            "build: ../..",
            "build: {context: ., dockerfile: ../../Dockerfile}",
        ] {
            let r = check(&format!("services:\n  a:\n    image: x\n    {bad}\n"));
            assert_eq!(r.risks.len(), 1, "{bad}: {:?}", r.risks);
        }
        assert_eq!(check("services: {a: {image: x}}\nsecrets: {k: {file: /etc/shadow}}\n").risks.len(), 1);
    }
}
