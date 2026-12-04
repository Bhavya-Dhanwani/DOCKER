//! Services on localhost, as in Docker Desktop: a `LoadBalancer` or `NodePort` service answers on 127.0.0.1 without
//! publishing anything by hand. A small background process beside the engine (Linux) asks the API server for the
//! services every few seconds and forwards their TCP ports to the cluster's first node. It also copies images the
//! engine has into the cluster when a pod waits for one, or when one given to `load` was rebuilt.
#[cfg(target_os = "linux")]
use crate::kube_sleep;
use docker_core::registry;
use docker_image::{Reference, Store};
use serde_json::Value;
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    error::Error,
    fs, io,
    net::{IpAddr, Ipv4Addr, Shutdown, SocketAddr, TcpListener, TcpStream, UdpSocket},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU16, AtomicU64, AtomicUsize, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

type Res<T = ()> = Result<T, Box<dyn Error>>;

const EVERY: Duration = Duration::from_secs(3);

/// Connections this process is forwarding, and when one last started, ended or carried a datagram (ms since 1970).
static OPEN: AtomicUsize = AtomicUsize::new(0);
static LAST: AtomicU64 = AtomicU64::new(0);

fn touch() {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64);
    LAST.store(now, Ordering::Relaxed);
}

fn dir() -> PathBuf {
    registry::data_dir().join("kubernetes")
}

/// The forwarder process, if one is there.
#[cfg(unix)]
fn running() -> Option<i32> {
    let pid: i32 = fs::read_to_string(dir().join("proxy.pid")).ok()?.trim().parse().ok()?;
    let ours = fs::read(format!("/proc/{pid}/cmdline")).is_ok_and(|c| String::from_utf8_lossy(&c).contains("__proxy-run"));
    ours.then_some(pid)
}

/// Start the forwarder in the background. An earlier one is replaced: it may belong to a cluster that is gone, or
/// to a program that has since been updated (which it then can no longer run).
pub fn start() -> Res {
    #[cfg(unix)]
    if let Some(old) = running() {
        // SAFETY: just a signal to a process we started
        unsafe { libc::kill(old, libc::SIGTERM) };
        for _ in 0..50 {
            if running().is_none() {
                break;
            }
            thread::sleep(Duration::from_millis(20));
        }
    }
    fs::create_dir_all(dir())?;
    let log = fs::File::create(dir().join("proxy.log"))?;
    let mut c = Command::new(std::env::current_exe()?);
    c.args(["kubernetes", "__proxy-run"]).current_dir(dir()).stdin(Stdio::null()).stdout(log.try_clone()?).stderr(log);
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

/// Where a forwarded port goes: the node port, and, for a service with `externalTrafficPolicy: Local` (ingress-nginx
/// has it), the (namespace, label selector) of its pods, since only a node that runs one of them takes the traffic.
#[derive(Debug, Clone, PartialEq)]
struct Behind {
    node_port: u16,
    local: Option<(String, String)>,
}

fn local_pods(service: &Value) -> Option<(String, String)> {
    if service["spec"]["externalTrafficPolicy"] != "Local" {
        return None;
    }
    let labels: Vec<String> = service["spec"]["selector"].as_object()?.iter().filter_map(|(k, v)| Some(format!("{k}={}", v.as_str()?))).collect();
    (!labels.is_empty()).then_some(())?;
    Some((service["metadata"]["namespace"].as_str()?.to_string(), labels.join(",")))
}

/// The node of a pod that is running and ready.
fn node_of_a_ready_pod(pods: &Value) -> Option<&str> {
    pods["items"].as_array()?.iter().find(|p| {
        p["status"]["conditions"].as_array().into_iter().flatten().any(|c| c["type"] == "Ready" && c["status"] == "True")
    })?["spec"]["nodeName"]
        .as_str()
}

/// (host port, is it UDP) -> what is behind it. A LoadBalancer also answers on its own service port.
fn wanted(services: &Value) -> BTreeMap<(u16, bool), Behind> {
    let mut map = BTreeMap::new();
    let mut balanced = vec![];
    for s in services["items"].as_array().into_iter().flatten() {
        let kind = s["spec"]["type"].as_str().unwrap_or("");
        if kind != "LoadBalancer" && kind != "NodePort" {
            continue;
        }
        for p in s["spec"]["ports"].as_array().into_iter().flatten() {
            let port = |k: &str| p[k].as_u64().and_then(|n| u16::try_from(n).ok());
            let (Some(node), proto @ ("TCP" | "UDP")) = (port("nodePort"), p["protocol"].as_str().unwrap_or("TCP")) else { continue };
            let udp = proto == "UDP";
            let behind = Behind { node_port: node, local: local_pods(s) };
            map.insert((node, udp), behind.clone());
            if kind == "LoadBalancer"
                && let Some(own) = port("port")
            {
                balanced.push(((own, udp), behind));
            }
        }
    }
    for (own, behind) in balanced {
        map.entry(own).or_insert(behind);
    }
    map
}

/// What a LoadBalancer service is told it got: the same words Docker Desktop shows.
const PUBLISHED: &str = r#"{"status":{"loadBalancer":{"ingress":[{"hostname":"localhost"}]}}}"#;

/// LoadBalancer services that do not say `localhost` yet: (namespace, name).
fn unpublished(services: &Value) -> Vec<(String, String)> {
    services["items"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|s| s["spec"]["type"] == "LoadBalancer" && s["status"]["loadBalancer"]["ingress"][0]["hostname"] != "localhost")
        .filter_map(|s| Some((s["metadata"]["namespace"].as_str()?.to_string(), s["metadata"]["name"].as_str()?.to_string())))
        .collect()
}

fn publish(ip: &str, certs: &[PathBuf; 3], namespace: &str, name: &str) {
    let _ = curl(ip, certs, &format!("namespaces/{namespace}/services/{name}/status"))
        .args(["-X", "PATCH", "-H", "Content-Type: application/merge-patch+json", "-d", PUBLISHED])
        .stdout(Stdio::null())
        .status();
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

/// curl, as the cluster's admin, for a path under the API server's `/api/v1/`.
fn curl(ip: &str, certs: &[PathBuf; 3], path: &str) -> Command {
    let mut c = Command::new("curl");
    c.args(["-sSf", "--max-time", "10", "--cacert"])
        .arg(&certs[0])
        .arg("--cert")
        .arg(&certs[1])
        .arg("--key")
        .arg(&certs[2])
        .arg(format!("https://{ip}:6443/api/v1/{path}"))
        .stderr(Stdio::null());
    c
}

/// One GET from the API server.
fn api(ip: &str, certs: &[PathBuf; 3], path: &str) -> Option<Value> {
    let out = curl(ip, certs, path).output().ok()?;
    out.status.success().then(|| serde_json::from_slice(&out.stdout).ok()).flatten()
}

/// Images pods are stuck on because they cannot get them.
fn stuck_images(pods: &Value) -> Vec<String> {
    let mut out: Vec<String> = pods["items"]
        .as_array()
        .into_iter()
        .flatten()
        .flat_map(|p| ["containerStatuses", "initContainerStatuses"].iter().flat_map(move |k| p["status"][k].as_array().into_iter().flatten()))
        .filter(|c| matches!(c["state"]["waiting"]["reason"].as_str(), Some("ErrImagePull" | "ImagePullBackOff" | "ErrImageNeverPull")))
        .filter_map(|c| c["image"].as_str().map(String::from))
        .collect();
    out.sort();
    out.dedup();
    out
}

#[derive(Default)]
struct Images {
    /// when an image was last copied for a waiting pod (the pod takes a while to notice)
    tried: HashMap<String, Instant>,
    /// what each loaded image looked like, to see a rebuild
    seen: HashMap<String, String>,
}

impl Images {
    fn sync(&mut self, node_name: &str, ip: &str, certs: &[PathBuf; 3]) {
        let store = Store::open(registry::data_dir().join("store"));
        let look = |name: &str| Reference::parse(name).ok().and_then(|r| store.get(&r).ok().flatten()).and_then(|m| serde_json::to_string(&m).ok());
        let mut copy = vec![];
        if let Some(pods) = api(ip, certs, "pods?fieldSelector=status.phase%3DPending") {
            for image in stuck_images(&pods) {
                // the engine names Docker Hub images without the "docker.io/library/" the cluster adds
                let name = image.trim_start_matches("docker.io/library/").trim_start_matches("docker.io/").to_string();
                if look(&name).is_some() && self.tried.get(&name).is_none_or(|t| t.elapsed() > Duration::from_secs(120)) {
                    self.tried.insert(name.clone(), Instant::now());
                    copy.push(name);
                }
            }
        }
        if let Some(node) = api(ip, certs, &format!("nodes/{node_name}")) {
            for name in node["metadata"]["annotations"]["sasta.docker/loaded"].as_str().unwrap_or("").split_whitespace() {
                let Some(now) = look(name) else { continue };
                if self.seen.insert(name.to_string(), now.clone()).is_some_and(|old| old != now) && !copy.iter().any(|c| c == name) {
                    copy.push(name.to_string());
                }
            }
        }
        for name in copy {
            println!("copying {name} into the cluster");
            let done = std::env::current_exe().and_then(|exe| Command::new(exe).args(["kubernetes", "load", &name]).stdin(Stdio::null()).status());
            if !done.is_ok_and(|s| s.success()) {
                println!("could not copy {name}");
            }
        }
    }
}

struct Forward {
    port: u16,
    udp: bool,
    node: Arc<AtomicU16>,
    ip: NodeIp,
    stop: Arc<AtomicBool>,
    thread: thread::JoinHandle<()>,
}

type NodeIp = Arc<std::sync::Mutex<IpAddr>>;

fn target(ip: &NodeIp, node: &AtomicU16) -> SocketAddr {
    SocketAddr::new(ip.lock().map(|i| *i).unwrap_or(IpAddr::V4(Ipv4Addr::LOCALHOST)), node.load(Ordering::Relaxed))
}

impl Forward {
    fn open(port: u16, udp: bool, node: u16, ip: NodeIp) -> io::Result<Forward> {
        let node = Arc::new(AtomicU16::new(node));
        let stop = Arc::new(AtomicBool::new(false));
        let own = ip.clone();
        let (n, s) = (node.clone(), stop.clone());
        let (port, thread) = if udp {
            let socket = UdpSocket::bind((Ipv4Addr::LOCALHOST, port))?;
            socket.set_read_timeout(Some(Duration::from_millis(300)))?; // to notice `stop`
            (socket.local_addr()?.port(), thread::spawn(move || forward_udp(socket, &ip, &n, s)))
        } else {
            let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, port))?;
            let port = listener.local_addr()?.port(); // the same unless any free port (0) was asked for
            let thread = thread::spawn(move || {
                for conn in listener.incoming() {
                    if s.load(Ordering::Relaxed) {
                        break;
                    }
                    let Ok(conn) = conn else {
                        thread::sleep(Duration::from_millis(100));
                        continue;
                    };
                    let to = target(&ip, &n);
                    thread::spawn(move || pipe(conn, to));
                }
            });
            (port, thread)
        };
        Ok(Forward { port, udp, node, ip: own, stop, thread })
    }

    /// Stop listening and free the port.
    fn close(self) {
        self.stop.store(true, Ordering::Relaxed);
        if !self.udp {
            let _ = TcpStream::connect((Ipv4Addr::LOCALHOST, self.port)); // wake the blocked accept
        }
        let _ = self.thread.join();
    }
}

/// A datagram "connection" ends after this long without traffic.
const UDP_IDLE: Duration = Duration::from_secs(60);

/// Each client address gets its own socket towards the node, so replies find their way back.
fn forward_udp(front: UdpSocket, ip: &NodeIp, node: &AtomicU16, stop: Arc<AtomicBool>) {
    type Sessions = Arc<std::sync::Mutex<HashMap<SocketAddr, Arc<UdpSocket>>>>;
    let sessions: Sessions = Arc::default();
    let mut buf = vec![0u8; 65535];
    let mut replies: Vec<thread::JoinHandle<()>> = Vec::new();
    while !stop.load(Ordering::Relaxed) {
        let Ok((n, client)) = front.recv_from(&mut buf) else { continue }; // timeout: look at `stop` again
        let up = {
            let Ok(mut map) = sessions.lock() else { return };
            match map.get(&client) {
                Some(u) => u.clone(),
                None => {
                    let Ok(u) = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)) else { continue };
                    let _ = u.set_read_timeout(Some(Duration::from_millis(300))); // to notice `stop`
                    let (Ok(reply), u) = (front.try_clone(), Arc::new(u)) else { continue };
                    map.insert(client, u.clone());
                    let (mine, sessions, stop) = (u.clone(), sessions.clone(), stop.clone());
                    replies.retain(|t| !t.is_finished());
                    replies.push(thread::spawn(move || {
                        let mut b = vec![0u8; 65535];
                        let mut last = Instant::now();
                        // this thread holds the listening socket too: it must end when the forward closes, or the port stays taken
                        while !stop.load(Ordering::Relaxed) && last.elapsed() < UDP_IDLE {
                            if let Ok(m) = mine.recv(&mut b) {
                                last = Instant::now();
                                let _ = reply.send_to(&b[..m], client);
                            }
                        }
                        if let Ok(mut map) = sessions.lock() {
                            map.remove(&client);
                        }
                    }));
                    u
                }
            }
        };
        touch();
        let _ = up.send_to(&buf[..n], target(ip, node));
    }
    for t in replies {
        let _ = t.join(); // `close` promises the port is free, and these threads hold it
    }
}

fn pipe(client: TcpStream, to: SocketAddr) {
    OPEN.fetch_add(1, Ordering::Relaxed);
    touch();
    carry(client, to);
    OPEN.fetch_sub(1, Ordering::Relaxed);
    touch();
}

fn carry(client: TcpStream, to: SocketAddr) {
    let Ok(server) = TcpStream::connect_timeout(&to, Duration::from_secs(5)) else { return };
    let _ = (client.set_nodelay(true), server.set_nodelay(true)); // see docker_core's port forwarder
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
    // the nodes pull this engine's own images from here, each with the password it keeps in its files
    crate::mirror::start(crate::kubernetes::NETWORK, &dir().join("images"), |authorization| {
        crate::kubernetes::mirror_passwords().iter().any(|p| crate::mirror::credential(p) == authorization)
    });
    // Windows and macOS get UDP services through this (their VM forwards only TCP)
    let datagrams = Arc::new(std::sync::Mutex::new(Vec::new()));
    match TcpListener::bind((Ipv4Addr::LOCALHOST, crate::udp_tunnel::PORT)) {
        Ok(l) => crate::udp_tunnel::serve(l, datagrams.clone()),
        Err(e) => println!("cannot open the UDP tunnel: {e}"),
    }
    let mut open: Vec<Forward> = vec![];
    let mut busy: HashSet<(u16, bool)> = HashSet::new(); // ports somebody else holds: say so once
    let mut certs = None;
    let mut images = Images::default();
    let mut missing = 0;
    #[cfg(target_os = "linux")]
    let mut plan = kube_sleep::Plan::new(kube_sleep::now(), kube_sleep::asleep());
    while missing < 3 {
        let node = registry::find(node_name).ok().filter(|e| e.running());
        let Some(address) = node.and_then(|e| e.ip) else {
            missing += 1;
            thread::sleep(EVERY);
            continue;
        };
        missing = 0;
        #[cfg(target_os = "linux")]
        if let Some(id) = registry::find(node_name).ok().map(|e| e.id) {
            let (open, changed) = docker_core::platform::published_activity(&id);
            let last = changed.max(LAST.load(Ordering::Relaxed)).max(kube_sleep::last_command());
            match plan.step(kube_sleep::now(), open + OPEN.load(Ordering::Relaxed), last, docker_core::platform::frozen(&id), kube_sleep::sleep_after()) {
                kube_sleep::Do::Sleep => {
                    println!("idle: going to sleep");
                    kube_sleep::sleep();
                }
                kube_sleep::Do::Wake => {
                    println!("waking up");
                    kube_sleep::wake();
                }
                kube_sleep::Do::Trim => kube_sleep::trim(),
                kube_sleep::Do::Nothing => {}
            }
            if plan.asleep.is_some() {
                thread::sleep(Duration::from_millis(100)); // a request is waiting for us to notice it
                continue;
            }
        }
        let first: IpAddr = address.parse().unwrap_or(IpAddr::V4(Ipv4Addr::LOCALHOST));
        if certs.is_none() {
            certs = kubeconfig().and_then(|c| certificates(&c)).ok();
        }
        match certs.as_ref().map(|c| api(&address, c, "services")) {
            Some(Some(list)) => {
                if let Some(c) = &certs {
                    for (namespace, name) in unpublished(&list) {
                        publish(&address, c, &namespace, &name);
                    }
                }
                let want = wanted(&list);
                // the first node takes any service's traffic, except a `Local` one's: that goes to a node running its pod
                let to = |b: &Behind| -> IpAddr {
                    let (Some((namespace, selector)), Some(c)) = (&b.local, &certs) else { return first };
                    let query = selector.replace('%', "%25").replace('=', "%3D").replace(',', "%2C").replace('/', "%2F");
                    api(&address, c, &format!("namespaces/{namespace}/pods?labelSelector={query}"))
                        .and_then(|pods| node_of_a_ready_pod(&pods).and_then(|n| registry::find(n).ok()))
                        .and_then(|node| node.ip?.parse().ok())
                        .unwrap_or(first)
                };
                let mut keep = vec![];
                for f in open.drain(..) {
                    match want.get(&(f.port, f.udp)) {
                        Some(b) => {
                            f.node.store(b.node_port, Ordering::Relaxed);
                            if let Ok(mut slot) = f.ip.lock() {
                                *slot = to(b);
                            }
                            keep.push(f);
                        }
                        None => f.close(),
                    }
                }
                open = keep;
                busy.retain(|p| want.contains_key(p));
                for (&(port, udp), b) in &want {
                    let n = b.node_port;
                    if open.iter().any(|f| f.port == port && f.udp == udp) {
                        continue;
                    }
                    let name = if udp { format!("{port}/udp") } else { port.to_string() };
                    match Forward::open(port, udp, n, Arc::new(std::sync::Mutex::new(to(b)))) {
                        Ok(f) => {
                            busy.remove(&(port, udp));
                            println!("127.0.0.1:{name} -> node port {n}");
                            open.push(f);
                        }
                        Err(e) if busy.insert((port, udp)) => println!("cannot forward port {name}: {e}"),
                        Err(_) => {}
                    }
                }
            }
            Some(None) => certs = None, // the API server is restarting, or the cluster was recreated
            None => {}
        }
        if let Ok(mut list) = datagrams.lock() {
            *list = open.iter().filter(|f| f.udp).map(|f| f.port).collect();
        }
        if let Some(c) = &certs {
            images.sync(node_name, &address, c);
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
        let got: Vec<_> = wanted(&v).into_iter().map(|(k, b)| (k, b.node_port, b.local)).collect();
        assert_eq!(got.iter().map(|(k, n, _)| (*k, *n)).collect::<Vec<_>>(), [((53, true), 31001), ((8080, false), 31000), ((30080, false), 30080), ((31000, false), 31000), ((31001, true), 31001)]);
        assert!(got.iter().all(|(.., local)| local.is_none()));
    }

    #[test]
    fn a_local_traffic_service_goes_to_a_node_with_a_ready_pod() {
        let v = serde_json::json!({ "items": [{ "metadata": { "namespace": "ing" }, "spec": { "type": "LoadBalancer", "externalTrafficPolicy": "Local",
            "selector": { "app.kubernetes.io/name": "n" }, "ports": [{ "port": 80, "nodePort": 30001 }] } }] });
        assert_eq!(wanted(&v)[&(80, false)].local, Some(("ing".into(), "app.kubernetes.io/name=n".into())));
        let pod = |node: &str, ready: &str| serde_json::json!({ "spec": { "nodeName": node }, "status": { "conditions": [{ "type": "Ready", "status": ready }] } });
        assert_eq!(node_of_a_ready_pod(&serde_json::json!({ "items": [pod("a", "False"), pod("b", "True")] })), Some("b"));
        assert_eq!(node_of_a_ready_pod(&serde_json::json!({ "items": [] })), None);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn datagrams_go_there_and_back_per_client() {
        let echo = UdpSocket::bind("127.0.0.1:0").unwrap();
        let node = echo.local_addr().unwrap().port();
        thread::spawn(move || {
            let mut b = [0u8; 64];
            while let Ok((n, from)) = echo.recv_from(&mut b) {
                let _ = echo.send_to(&b[..n], from);
            }
        });
        let f = Forward::open(0, true, node, Arc::new(std::sync::Mutex::new(IpAddr::V4(Ipv4Addr::LOCALHOST)))).unwrap();
        for msg in [&b"one"[..], b"two"] {
            let c = UdpSocket::bind("127.0.0.1:0").unwrap();
            c.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
            for _ in 0..2 {
                c.send_to(msg, ("127.0.0.1", f.port)).unwrap();
                let mut b = [0u8; 64];
                let (n, from) = c.recv_from(&mut b).unwrap();
                assert_eq!((&b[..n], from.port()), (msg, f.port));
            }
        }
        let port = f.port;
        f.close();
        UdpSocket::bind(("127.0.0.1", port)).unwrap_or_else(|_| panic!("port still held"));
    }

    #[test]
    fn load_balancers_without_the_localhost_status_get_it() {
        let svc = |kind: &str, name: &str, status: Value| serde_json::json!({ "metadata": { "namespace": "d", "name": name }, "spec": { "type": kind }, "status": status });
        let v = serde_json::json!({ "items": [
            svc("LoadBalancer", "new", serde_json::json!({ "loadBalancer": {} })),
            svc("LoadBalancer", "done", serde_json::from_str::<Value>(PUBLISHED).unwrap()["status"].clone()),
            svc("NodePort", "np", Value::Null),
        ]});
        assert_eq!(unpublished(&v), [("d".to_string(), "new".to_string())]);
    }

    #[test]
    fn only_pods_waiting_for_an_image_ask_for_it() {
        let wait = |reason: &str, image: &str| serde_json::json!({ "image": image, "state": { "waiting": { "reason": reason } } });
        let v = serde_json::json!({ "items": [
            { "status": { "containerStatuses": [wait("ImagePullBackOff", "docker.io/library/a:1"), wait("ContainerCreating", "b:1")] } },
            { "status": { "initContainerStatuses": [wait("ErrImageNeverPull", "c:1")] } },
            { "status": { "containerStatuses": [wait("ErrImagePull", "docker.io/library/a:1")] } },
        ]});
        assert_eq!(stuck_images(&v), ["c:1", "docker.io/library/a:1"].map(String::from).into_iter().collect::<std::collections::BTreeSet<_>>().into_iter().collect::<Vec<_>>());
    }

    // The forwarder only runs beside the Linux engine. On Windows this loopback test lost the peer's end-of-stream
    // about once in forty runs of the whole suite (cause unknown), so it runs where the code does.
    #[cfg(target_os = "linux")]
    #[test]
    fn a_closed_forward_frees_its_port() {
        let echo = TcpListener::bind("127.0.0.1:0").unwrap();
        let node = echo.local_addr().unwrap().port();
        thread::spawn(move || {
            // one thread each: a stray connection to this port (other tests use loopback too) must not block ours
            for mut c in echo.incoming().flatten() {
                thread::spawn(move || {
                    let mut r = c.try_clone().unwrap();
                    let _ = io::copy(&mut r, &mut c);
                });
            }
        });
        let f = Forward::open(0, false, node, Arc::new(std::sync::Mutex::new(IpAddr::V4(Ipv4Addr::LOCALHOST)))).unwrap();
        let free = f.port;
        let mut c = TcpStream::connect(("127.0.0.1", free)).unwrap();
        c.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
        io::Write::write_all(&mut c, b"ping").unwrap();
        c.shutdown(Shutdown::Write).unwrap();
        let mut back = String::new();
        io::Read::read_to_string(&mut c, &mut back).unwrap();
        assert_eq!(back, "ping");
        f.close();
        TcpListener::bind(("127.0.0.1", free)).unwrap();
    }
}
