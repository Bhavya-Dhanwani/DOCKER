//! `docker kubernetes` and `docker kubectl`: a real single-node Kubernetes cluster, as in Docker Desktop.
//!
//! The cluster is k3s (a certified Kubernetes distribution): every node is one privileged container of this engine,
//! the first one the control plane (which also runs pods), the others workers.
//! Every step is an ordinary `docker` command run through this same binary, so Windows and macOS reach the VM the
//! usual way; only the kubeconfig and the files given to `kubectl -f` are handled on this computer.
use crate::{kube_deploy, kube_proxy, kube_sleep, udp_tunnel};
use docker_core::networks::Subnet;
use serde_yaml::{Mapping, Value};
use std::{
    error::Error,
    fs,
    io::Write,
    net::Ipv4Addr,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};

type Res<T = ()> = Result<T, Box<dyn Error>>;

/// The first node's container; workers are `sasta-kubernetes-2`, `-3`, ...
const NAME: &str = "sasta-kubernetes";
/// Set for `kubernetes enable`: leave the user's kubeconfig alone.
pub const NO_KUBECONFIG: &str = "SASTA_NO_KUBECONFIG";
/// The kubeconfig context, cluster and user.
const CONTEXT: &str = "sasta-docker";
/// The network the nodes find each other on, by name.
pub const NETWORK: &str = "sasta-k8s";
const IMAGE: &str = "rancher/k3s:v1.37.2-k3s1";
const MAX_NODES: u32 = 10;
/// Annotation on the first node: the images given to `load`, so a node added later gets them too.
const LOADED: &str = "sasta.docker/loaded";
/// A node's state, kept by `disable` and deleted by `reset`: (volume name suffix, path).
const VOLUMES: [(&str, &str); 5] = [
    ("server", "/var/lib/rancher/k3s"),
    ("kubelet", "/var/lib/kubelet"),
    ("cni", "/var/lib/cni"),
    ("node", "/etc/rancher"),
    ("log", "/var/log"),
];
/// Runs before k3s: cgroup v2 only lets a group with no processes of its own hand controllers to its children,
/// so move ourselves into one; kubelet also wants shared mounts.
const BOOT: &str = "mkdir -p /sys/fs/cgroup/init; \
for p in $(cat /sys/fs/cgroup/cgroup.procs); do echo $p > /sys/fs/cgroup/init/cgroup.procs 2>/dev/null; done; \
for c in $(cat /sys/fs/cgroup/cgroup.controllers); do echo +$c > /sys/fs/cgroup/cgroup.subtree_control; done; \
mount --make-rshared /; mkdir -p /etc/rancher/k3s; GW=$(ip route | awk '/^default/{print $3}'); \
[ -s /etc/rancher/sasta-mirror.token ] || (umask 077; head -c 24 /dev/urandom | od -An -tx1 | tr -d ' \\n' > /etc/rancher/sasta-mirror.token); \
T=$(cat /etc/rancher/sasta-mirror.token); \
rm -f /etc/rancher/k3s/registries.yaml; (umask 077; printf 'mirrors:\\n  docker.io:\\n    endpoint:\\n      - \"http://%s:5757\"\\nconfigs:\\n  \"%s:5757\":\\n    auth:\\n      username: sasta\\n      password: %s\\n' $GW $GW $T > /etc/rancher/k3s/registries.yaml); ";
/// k3s's own load balancer is off: the forwarder is the load balancer, and says so on the service
/// (`EXTERNAL-IP localhost`, as in Docker Desktop). That also saves its pods on every node.
const SERVER: &str = "exec /bin/k3s server --tls-san=127.0.0.1 --disable=servicelb";
/// Storage classes that cloud manifests ask for by name, all served by k3s's local-path provisioner.
const STORAGE_CLASSES: &str = "M=/var/lib/rancher/k3s/server/manifests; mkdir -p $M; \
for c in gp2 gp3 standard hostpath; do printf -- '---\\napiVersion: storage.k8s.io/v1\\nkind: StorageClass\\nmetadata:\\n  name: %s\\nprovisioner: rancher.io/local-path\\nvolumeBindingMode: WaitForFirstConsumer\\nreclaimPolicy: Delete\\n' $c; done > $M/sasta-storage.yaml; ";
/// With ingress on: Traefik also serves Ingress objects written for ingress-nginx (its annotations, class `nginx`).
const NGINX_COMPAT: &str = "printf 'apiVersion: helm.cattle.io/v1\\nkind: HelmChartConfig\\nmetadata:\\n  name: traefik\\n  namespace: kube-system\\nspec:\\n  valuesContent: |-\\n    providers:\\n      kubernetesIngressNGINX:\\n        enabled: true\\n' > $M/sasta-traefik.yaml; \
printf 'apiVersion: networking.k8s.io/v1\\nkind: IngressClass\\nmetadata:\\n  name: nginx\\nspec:\\n  controller: k8s.io/ingress-nginx\\n' > $M/sasta-nginx-class.yaml; ";
const NO_NGINX_COMPAT: &str = "rm -f $M/sasta-traefik.yaml $M/sasta-nginx-class.yaml; ";
/// Marker volumes: what `enable` was asked for, so that `disable` + `enable` brings the same cluster back
/// (`reset` removes them with the data).
const INGRESS: &str = "sasta-k8s-opt-ingress-nginx";
const TRAEFIK_INGRESS: &str = "sasta-k8s-opt-ingress-traefik";
/// What `--ingress` installs: the very ingress-nginx people use on kind and Docker Desktop, so every annotation
/// means the same. (Its project stopped releasing in 2026: `--ingress=traefik` is the maintained alternative.)
const NGINX_MANIFEST: &str = "https://raw.githubusercontent.com/kubernetes/ingress-nginx/controller-v1.15.1/deploy/static/provider/cloud/deploy.yaml";
/// metrics-server is on unless this exists (HPA and `kubectl top` need it, and it is small).
const NO_METRICS: &str = "sasta-k8s-opt-no-metrics";
const VERSION: &str = "sasta-k8s-opt-version-";
/// The cluster had ingress at some point: the Helm controller stays, because only it can uninstall Traefik.
const HELM: &str = "sasta-k8s-opt-helm";

/// Optional parts. Ingress is off unless asked for: it costs memory and disk.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
struct Addons {
    /// On 127.0.0.1:80 and :443.
    ingress: Ingress,
    /// metrics-server: `kubectl top` and autoscaling. On unless turned off.
    metrics: bool,
}

#[derive(Debug, Clone, Copy, Default, PartialEq)]
enum Ingress {
    #[default]
    Off,
    /// ingress-nginx, applied once the cluster runs.
    Nginx,
    /// k3s's own (needs the Helm controller, which installs it).
    Traefik,
}

fn server_command(a: Addons, had_ingress: bool) -> String {
    let traefik = a.ingress == Ingress::Traefik;
    let mut c = format!("{STORAGE_CLASSES}{}{SERVER}", if traefik { NGINX_COMPAT } else { NO_NGINX_COMPAT });
    if !traefik {
        c.push_str(" --disable=traefik");
        if !had_ingress {
            c.push_str(" --disable-helm-controller");
        }
    }
    if !a.metrics {
        c.push_str(" --disable=metrics-server");
    }
    c
}

fn remembered_addons(volumes: &[String]) -> Addons {
    let has = |name: &str| volumes.iter().any(|v| v == name);
    let ingress = if has(INGRESS) { Ingress::Nginx } else if has(TRAEFIK_INGRESS) { Ingress::Traefik } else { Ingress::Off };
    Addons { ingress, metrics: !has(NO_METRICS) }
}

fn remembered_image(volumes: &[String]) -> Option<String> {
    volumes.iter().find_map(|v| v.strip_prefix(VERSION)).map(|tag| format!("rancher/k3s:{tag}"))
}
const AGENT: &str = "exec /bin/k3s agent";
/// Make the Go programs (API server, kubelet, containerd) collect garbage sooner: less memory for a little more CPU.
const LEAN: &str = "GOGC=50";

const USAGE: &str = "\
usage:
  docker kubernetes enable [--nodes 1-10] [--version v1.36.6] [-p [ip:]host:port]... [--api-port 6443]
                           [--image rancher/k3s:<tag>] [--ingress|--ingress=traefik|--no-ingress] [--metrics|--no-metrics]
                           (metrics-server is on by default; ingress is off)
                           [--sleep-after 10m|off]  (off by default: an idle cluster freezes and gives its memory
                                        back; the next request wakes it in a few seconds. Its jobs wait too)
                           (--nodes also adds or removes nodes of a running cluster)
  docker kubernetes status
  docker kubernetes load <image>...     make a local image (docker build / pull) usable in pods, on every node
  docker kubernetes deploy [folder] [--only image,...] [--skip-build]
                                        build and apply a project described by its skaffold.yaml
  docker kubernetes disable             stop the cluster (its data is kept)
  docker kubernetes reset               delete the cluster and all its data
  docker kubernetes kubeconfig          print the cluster's kubeconfig
  docker kubectl <args>...              the cluster's own kubectl
LoadBalancer and NodePort services answer on 127.0.0.1. A pod asking for an image that only this engine
has gets it copied in by itself.";

pub fn run(args: &[String]) -> Res<i32> {
    if args[0] == "kubectl" {
        return kubectl(&args[1..]);
    }
    let rest = args.get(2..).unwrap_or_default();
    // these talk to the nodes from inside, which a sleeping cluster cannot answer
    if matches!(args.get(1).map(String::as_str), Some("enable" | "start" | "disable" | "stop" | "reset" | "load" | "deploy" | "kubeconfig")) {
        wake();
    }
    match args.get(1).map(String::as_str) {
        // internal: beside the engine
        Some("__nap") => {
            #[cfg(target_os = "linux")]
            match rest.first().map(String::as_str) {
                Some("wake") => kube_sleep::wake(),
                _ => println!("{}", if kube_sleep::asleep() { "asleep" } else { "awake" }),
            }
            Ok(0)
        }
        Some("enable" | "start") => enable(rest),
        Some("disable" | "stop") => disable(false),
        Some("reset") => disable(true),
        Some("status") => status(),
        Some("load") => load(rest),
        Some("deploy") => deploy(rest),
        Some("kubeconfig") => {
            print!("{}", cluster_config(api_port()?)?);
            Ok(0)
        }
        // internal: the process that puts services on localhost (runs beside the engine)
        Some("__proxy") => kube_proxy::start().map(|()| 0),
        // internal: runs on the computer itself (Windows, macOS)
        Some("__udp-relay") => {
            // one at a time: whoever holds this port is the relay
            if let Ok(_only) = std::net::TcpListener::bind(("127.0.0.1", udp_tunnel::PORT + 1)) {
                udp_tunnel::relay(([127, 0, 0, 1], udp_tunnel::PORT).into(), Duration::from_secs(2));
            }
            Ok(0)
        }
        Some("__proxy-run") => kube_proxy::serve(NAME, || output(&["exec", NAME, "cat", "/etc/rancher/k3s/k3s.yaml"])).map(|()| 0),
        None | Some("help" | "--help" | "-h") => {
            println!("{USAGE}");
            Ok(0)
        }
        Some(other) => Err(format!("unknown command `kubernetes {other}`\n{USAGE}").into()),
    }
}

/// Thaw a sleeping cluster and note that it is in use. (An engine that knows nothing of sleep has none asleep.)
fn wake() {
    let _ = output(&["kubernetes", "__nap", "wake"]);
}

/// This binary again.
fn docker(args: &[&str]) -> Res<Command> {
    let mut c = Command::new(std::env::current_exe()?);
    c.args(args);
    Ok(c)
}

/// Run quietly; Ok(stdout) or the error text.
fn output(args: &[&str]) -> Res<String> {
    let o = docker(args)?.stdin(Stdio::null()).output()?;
    if o.status.success() {
        return Ok(String::from_utf8_lossy(&o.stdout).into_owned());
    }
    let err = String::from_utf8_lossy(&o.stderr);
    Err(err.trim().trim_start_matches("docker: ").to_string().into())
}

/// Run with the output on the terminal.
fn show(args: &[&str]) -> Res {
    let status = docker(args)?.status()?;
    if status.success() { Ok(()) } else { Err(format!("`docker {}` failed", args.join(" ")).into()) }
}

#[derive(Debug, PartialEq)]
struct Node {
    /// 1 = the control plane.
    n: u32,
    running: bool,
    image: String,
}

fn node_name(n: u32) -> String {
    if n == 1 { NAME.into() } else { format!("{NAME}-{n}") }
}

/// The first node keeps the short names (`sasta-k8s-server`), a worker adds its number (`sasta-k8s-2-server`).
fn volume_name(n: u32, suffix: &str) -> String {
    if n == 1 { format!("sasta-k8s-{suffix}") } else { format!("sasta-k8s-{n}-{suffix}") }
}

/// The number of the node a container belongs to; None for other containers.
pub fn node_number(container: &str) -> Option<u32> {
    match container.strip_prefix(NAME)? {
        "" => Some(1),
        rest => rest.strip_prefix('-')?.parse().ok().filter(|n| (2..=MAX_NODES).contains(n)),
    }
}

/// `ps -a --format "{{.Names}}|{{.State}}|{{.Image}}"`, the cluster's lines only, first node first.
fn parse_nodes(list: &str) -> Vec<Node> {
    let mut nodes: Vec<Node> = list
        .lines()
        .filter_map(|l| {
            let mut f = l.trim().split('|');
            let n = node_number(f.next()?)?;
            Some(Node { n, running: f.next()? == "running", image: f.next()?.to_string() })
        })
        .collect();
    nodes.sort_by_key(|n| n.n);
    nodes
}

fn nodes() -> Res<Vec<Node>> {
    Ok(parse_nodes(&output(&["ps", "-a", "--format", "{{.Names}}|{{.State}}|{{.Image}}"])?))
}

/// The cluster's volumes that exist.
fn volumes() -> Res<Vec<String>> {
    Ok(output(&["volume", "ls"])?.lines().filter_map(|l| l.split_whitespace().next()).filter(|v| v.starts_with("sasta-k8s-")).map(String::from).collect())
}

/// How many nodes the cluster had, going by the data it left (so `disable` + `enable` brings them all back).
fn remembered_nodes(volumes: &[String]) -> u32 {
    (2..=MAX_NODES).rev().find(|&n| volumes.contains(&volume_name(n, "node"))).unwrap_or(1)
}

fn require_running() -> Res {
    if nodes()?.iter().any(|n| n.n == 1 && n.running) { Ok(()) } else { Err("Kubernetes is not running: start it with `docker kubernetes enable`".into()) }
}

/// The host port the API server is published on.
fn api_port() -> Res<u16> {
    let out = output(&["port", NAME, "6443/tcp"])?;
    out.lines().next().and_then(|l| l.trim().rsplit(':').next()?.parse().ok()).ok_or_else(|| "cannot tell the API server's port".into())
}

struct Options {
    nodes: Option<u32>,
    ports: Vec<String>,
    api_port: Option<u16>,
    image: Option<String>,
    ingress: Option<Ingress>,
    metrics: Option<bool>,
    /// `--sleep-after`: Some(None) turns sleeping off.
    sleep: Option<Option<u64>>,
}

fn options(args: &[String]) -> Res<Options> {
    let mut o = Options { nodes: None, ports: vec![], api_port: None, image: None, ingress: None, metrics: None, sleep: None };
    let mut it = args.iter();
    while let Some(a) = it.next() {
        let (flag, inline) = match a.split_once('=') {
            Some((f, v)) if f.starts_with("--") => (f, Some(v.to_string())),
            _ => (a.as_str(), None),
        };
        let mut value = || inline.clone().or_else(|| it.next().cloned()).ok_or_else(|| format!("{flag} needs a value"));
        match flag {
            "--nodes" => o.nodes = Some(value()?.parse().ok().filter(|n| (1..=MAX_NODES).contains(n)).ok_or_else(|| format!("--nodes needs a number from 1 to {MAX_NODES}"))?),
            "--ingress" => {
                o.ingress = Some(match inline.as_deref() {
                    None | Some("nginx") => Ingress::Nginx,
                    Some("traefik") => Ingress::Traefik,
                    Some(other) => return Err(format!("--ingress is nginx or traefik, not {other:?}").into()),
                })
            }
            "--no-ingress" => o.ingress = Some(Ingress::Off),
            "--metrics" => o.metrics = Some(true),
            "--no-metrics" => o.metrics = Some(false),
            "--sleep-after" => o.sleep = Some(kube_sleep::parse(&value()?)?),
            "-p" | "--publish" => o.ports.push(value()?),
            "--api-port" => o.api_port = Some(value()?.parse().map_err(|_| "--api-port needs a port number")?),
            "--image" => o.image = Some(value()?),
            "--version" => o.image = Some(image_of(&value()?)),
            _ => return Err(format!("unknown option {a:?}\n{USAGE}").into()),
        }
    }
    Ok(o)
}

/// `v1.36.6` (or `1.36.6`, or `v1.36.6+k3s1` as k3s writes it) -> the k3s image of that Kubernetes version.
fn image_of(version: &str) -> String {
    let v = version.trim_start_matches('v').replace('+', "-");
    let release = if v.contains("-k3s") { v } else { format!("{v}-k3s1") };
    format!("rancher/k3s:v{release}")
}

/// `docker run` for node `n`; `token` joins a worker to the control plane.
fn run_args(n: u32, image: &str, o: &Options, server: &str, token: Option<&str>, address: Option<Ipv4Addr>) -> Vec<String> {
    let name = node_name(n);
    let mut a: Vec<String> = ["run", "-d", "--name", &name, "--hostname", &name, "--network", NETWORK, "--privileged", "--restart", "always", "--tmpfs", "/run:exec", "-e", LEAN].map(String::from).into();
    if let Some(ip) = address {
        a.extend(["--ip".into(), ip.to_string()]);
    }
    for (suffix, path) in VOLUMES {
        a.extend(["-v".into(), format!("{}:{path}", volume_name(n, suffix))]);
    }
    match token {
        Some(t) => a.extend(["-e".into(), format!("K3S_URL=https://{NAME}:6443"), "-e".into(), format!("K3S_TOKEN={t}")]),
        None => {
            a.extend(["-p".into(), format!("127.0.0.1:{}:6443", o.api_port.unwrap_or(6443))]);
            for p in &o.ports {
                a.extend(["-p".into(), p.clone()]);
            }
        }
    }
    let command = format!("{BOOT}{}", if token.is_some() { AGENT } else { server });
    a.extend(["--entrypoint", "sh", image, "-c", &command].map(String::from));
    a
}

/// Node `n` has the same address however often its container is made anew: k3s remembers addresses, and one that
/// changed makes the server restart itself and the workers fail for a minute or more. Taken from the top of the
/// subnet, which the engine's own rotation reaches last.
fn node_address(subnet: Subnet, n: u32) -> Option<Ipv4Addr> {
    (subnet.size() >= 32).then(|| subnet.addr(subnet.size() - 16 + n))
}

fn node_subnet() -> Res<Subnet> {
    let v: Value = serde_yaml::from_str(&output(&["inspect", "--type", "network", NETWORK])?)?;
    Ok(Subnet::parse(v[0]["IPAM"]["Config"][0]["Subnet"].as_str().ok_or("the cluster's network has no subnet")?)?)
}

/// Start a stopped node; one the engine is already bringing back (after the VM started) is fine too.
fn resume_node(name: &str) -> Res {
    match output(&["start", name]) {
        Err(e) if !e.to_string().contains("already running") => Err(e),
        _ => Ok(()),
    }
}

fn start_node(args: &[String]) -> Res {
    show(&args.iter().map(String::as_str).collect::<Vec<_>>())
}

fn enable(args: &[String]) -> Res<i32> {
    let o = options(args)?;
    if cfg!(target_os = "linux") && docker_core::registry::rootless() {
        return Err("Kubernetes needs the rootful engine: run it with sudo".into());
    }
    let before = nodes()?;
    let had = volumes()?;
    let was = remembered_addons(&had);
    let addons = Addons { ingress: o.ingress.unwrap_or(was.ingress), metrics: o.metrics.unwrap_or(was.metrics) };
    let running_image = before.iter().find(|n| n.n == 1).map(|s| s.image.clone());
    let changed = !o.ports.is_empty() || o.api_port.is_some() || addons != was || o.image.as_ref().is_some_and(|i| running_image.as_ref() != Some(i));
    let want = o.nodes.unwrap_or_else(|| remembered_nodes(&had));
    if !output(&["network", "ls"])?.lines().any(|l| l.split_whitespace().any(|w| w == NETWORK)) {
        output(&["network", "create", NETWORK])?;
    }
    let subnet = node_subnet()?;
    let server = before.iter().find(|n| n.n == 1);
    let image = o.image.clone().or_else(|| server.map(|s| s.image.clone())).or_else(|| remembered_image(&had)).unwrap_or_else(|| IMAGE.into());
    match server {
        Some(s) if s.running && changed => return Err("Kubernetes is already running: `docker kubernetes disable` first to change its ports, version or add-ons (the data is kept)".into()),
        Some(s) if s.running => {}
        Some(_) if !changed => resume_node(NAME)?,
        old => {
            if old.is_some() {
                output(&["rm", "-f", NAME])?;
            }
            println!("Starting Kubernetes (the first time downloads about 85 MB)...");
            let command = server_command(addons, had.iter().any(|v| v == HELM));
            start_node(&run_args(1, &image, &o, &command, None, node_address(subnet, 1)))?;
        }
    }
    remember(&had, addons, &image)?;
    if let Some(sleep) = o.sleep {
        for old in had.iter().filter(|v| v.starts_with(kube_sleep::OPTION)) {
            output(&["volume", "rm", old])?;
        }
        if let Some(seconds) = sleep {
            output(&["volume", "create", &format!("{}{seconds}", kube_sleep::OPTION)])?;
        }
    }
    println!("Waiting for the cluster to be ready...");
    wait_ready()?;
    // workers that are no longer wanted leave the cluster, and take their data with them
    for n in (want + 1)..=MAX_NODES {
        let exists = before.iter().any(|x| x.n == n);
        if !exists && !had.contains(&volume_name(n, "node")) {
            continue;
        }
        println!("Removing node {}", node_name(n));
        // retried: a cluster that is just coming back restarts its API server once
        wait_for("the API server", || output(&["exec", NAME, "kubectl", "delete", "node", &node_name(n), "--ignore-not-found"]).map(|_| ()))?;
        if exists {
            output(&["rm", "-f", &node_name(n)])?;
        }
        remove_volumes(had.iter().filter(|v| VOLUMES.iter().any(|(s, _)| **v == volume_name(n, s))))?;
    }
    let mut added = vec![];
    if want > 1 {
        let token = output(&["exec", NAME, "cat", "/var/lib/rancher/k3s/server/node-token"])?.trim().to_string();
        for n in 2..=want {
            match before.iter().find(|x| x.n == n) {
                Some(w) if w.image == image && w.running => {}
                Some(w) if w.image == image => resume_node(&node_name(n))?,
                old => {
                    if old.is_some() {
                        output(&["rm", "-f", &node_name(n)])?;
                    }
                    println!("Adding node {}", node_name(n));
                    added.push(node_name(n));
                    start_node(&run_args(n, &image, &o, "", Some(&token), node_address(subnet, n)))?;
                }
            }
        }
    }
    // a cluster coming back on old data: only call it ready after it has stayed ready for a while (one made before
    // nodes had fixed addresses restarts itself once, a few seconds in)
    let returning = server.is_none_or(|s| !s.running) && had.contains(&volume_name(1, "server"));
    wait_nodes(want, if returning { Duration::from_secs(12) } else { Duration::ZERO })?;
    if addons.ingress != Ingress::Traefik && had.iter().any(|v| v == HELM) {
        remove_ingress()?;
    }
    if addons.ingress != Ingress::Nginx && was.ingress == Ingress::Nginx {
        println!("Removing ingress-nginx...");
        wait_for("ingress-nginx", || output(&["exec", NAME, "kubectl", "delete", "-f", NGINX_MANIFEST, "--ignore-not-found"]).map(|_| ()))?;
    }
    if addons.ingress == Ingress::Nginx {
        install_nginx()?;
    }
    if !added.is_empty() {
        let images = loaded_images()?;
        if !images.is_empty() {
            // an image deleted from the engine since then cannot be copied: the cluster is still fine
            if let Err(e) = import(&images, &added) {
                eprintln!("docker: warning: new nodes are missing local images ({e}); run `docker kubernetes load` again");
            }
        }
    }
    output(&["kubernetes", "__proxy"])?;
    crate::vm::start_udp_relay();
    // `docker try` borrows the cluster: the user's kubectl keeps pointing where it does
    if std::env::var_os(NO_KUBECONFIG).is_some() {
        println!("Kubernetes is ready");
        return Ok(0);
    }
    let path = kubeconfig_path()?;
    let ours = cluster_config(api_port()?)?;
    edit_config(&path, |old| merge(old, &ours))?;
    println!("Kubernetes is ready with {want} node{}. kubectl context \"{CONTEXT}\" written to {}", if want == 1 { "" } else { "s" }, path.display());
    println!("Try: docker kubectl get nodes     (or your own kubectl)");
    Ok(0)
}

fn remember(had: &[String], addons: Addons, image: &str) -> Res {
    let version = image.strip_prefix("rancher/k3s:").map(|tag| format!("{VERSION}{tag}"));
    for (name, wanted) in [(INGRESS, addons.ingress == Ingress::Nginx), (TRAEFIK_INGRESS, addons.ingress == Ingress::Traefik), (NO_METRICS, !addons.metrics)] {
        match (wanted, had.iter().any(|v| v == name)) {
            (true, false) => drop(output(&["volume", "create", name])?),
            (false, true) => drop(output(&["volume", "rm", name])?),
            _ => {}
        }
    }
    if addons.ingress == Ingress::Traefik && !had.iter().any(|v| v == HELM) {
        output(&["volume", "create", HELM])?;
    }
    for old in had.iter().filter(|v| v.starts_with(VERSION) && Some(*v) != version.as_ref()) {
        output(&["volume", "rm", old])?;
    }
    if let Some(v) = version
        && !had.contains(&v)
    {
        output(&["volume", "create", &v])?;
    }
    Ok(())
}

/// ingress-nginx as its project publishes it, and wait until it takes requests (and Ingress objects: it also
/// registers a check that refuses them while it is down).
fn install_nginx() -> Res {
    println!("Installing ingress-nginx (the first time downloads about 120 MB)...");
    wait_for("ingress-nginx", || output(&["exec", NAME, "kubectl", "apply", "-f", NGINX_MANIFEST]).map(|_| ()))?;
    wait_for("ingress-nginx", || output(&["exec", NAME, "kubectl", "-n", "ingress-nginx", "rollout", "status", "deployment/ingress-nginx-controller", "--timeout=5s"]).map(|_| ()))
}

/// Take Traefik out. k3s starts its own uninstall, but a cluster that is just coming back restarts itself in the
/// middle of it and leaves Traefik running, so remove what it installed. (Nothing to do the next time.)
fn remove_ingress() -> Res {
    const TRAEFIK: &str = "app.kubernetes.io/name=traefik";
    let commands: [&[&str]; 3] = [
        &["-n", "kube-system", "delete", "deployment,service,serviceaccount,configmap", "-l", TRAEFIK],
        &["delete", "ingressclass,clusterrole,clusterrolebinding", "-l", TRAEFIK],
        &["-n", "kube-system", "delete", "secret", "-l", "owner=helm,name in (traefik,traefik-crd)"],
    ];
    for c in commands {
        let args = [&["exec", NAME, "kubectl"], c, &["--ignore-not-found"]].concat();
        wait_for("the API server", || output(&args).map(|_| ()))?;
    }
    Ok(())
}

fn kubectl_nodes() -> Res<String> {
    output(&["exec", NAME, "kubectl", "get", "nodes", "--no-headers"])
}

/// How many nodes `kubectl get nodes --no-headers` calls Ready ("NotReady" is not).
fn ready_count(table: &str) -> u32 {
    table.lines().filter(|l| l.split_whitespace().nth(1).is_some_and(|s| s.split(',').any(|w| w == "Ready"))).count() as u32
}

/// Poll until `check` passes, for four minutes.
fn wait_for(what: &str, mut check: impl FnMut() -> Res<()>) -> Res {
    let start = Instant::now();
    loop {
        match check() {
            Ok(()) => return Ok(()),
            Err(e) if start.elapsed() > Duration::from_secs(240) => return Err(format!("{what} did not become ready in 4 minutes: {}\nSee `docker logs {NAME}`", e.to_string().trim()).into()),
            Err(_) => thread::sleep(Duration::from_secs(2)),
        }
    }
}

fn wait_ready() -> Res {
    // the first node, then the cluster's DNS: pods cannot resolve names before it is up
    wait_for("the cluster", || {
        let table = kubectl_nodes()?;
        if !table.lines().any(|l| l.split_whitespace().next() == Some(NAME) && ready_count(l) == 1) {
            return Err(table.into());
        }
        output(&["exec", NAME, "kubectl", "-n", "kube-system", "rollout", "status", "deployment/coredns", "--timeout=5s"]).map(|_| ())
    })
}

/// Every node Ready, and still so after `hold`.
fn wait_nodes(want: u32, hold: Duration) -> Res {
    let mut steady = Steady::new(hold);
    wait_for("every node", || {
        let table = kubectl_nodes();
        let ready = table.as_ref().is_ok_and(|t| ready_count(t) >= want);
        if steady.see(ready, Instant::now()) { Ok(()) } else { Err(table?.into()) }
    })
}

/// True once something has been true without a break for `hold`.
struct Steady {
    hold: Duration,
    since: Option<Instant>,
}

impl Steady {
    fn new(hold: Duration) -> Steady {
        Steady { hold, since: None }
    }

    fn see(&mut self, ok: bool, now: Instant) -> bool {
        self.since = ok.then(|| self.since.unwrap_or(now));
        self.since.is_some_and(|s| now.duration_since(s) >= self.hold)
    }
}

fn remove_volumes<'a>(names: impl Iterator<Item = &'a String>) -> Res {
    for v in names {
        output(&["volume", "rm", v])?;
    }
    Ok(())
}

fn disable(delete_data: bool) -> Res<i32> {
    // workers first
    for node in nodes()?.iter().rev() {
        output(&["rm", "-f", &node_name(node.n)])?;
    }
    if delete_data {
        remove_volumes(volumes()?.iter())?;
        let _ = output(&["network", "rm", NETWORK]); // it may never have existed
    }
    forget_kubeconfig()?;
    println!("{}", if delete_data { "Kubernetes deleted, with all its data" } else { "Kubernetes stopped (its data is kept; `docker kubernetes reset` deletes it)" });
    Ok(0)
}

fn status() -> Res<i32> {
    match nodes()?.first() {
        None => println!("Kubernetes: disabled (`docker kubernetes enable`)"),
        Some(s) if s.n != 1 || !s.running => println!("Kubernetes: stopped (`docker kubernetes enable`)"),
        Some(_) if output(&["kubernetes", "__nap"]).is_ok_and(|s| s.trim() == "asleep") => println!("Kubernetes: asleep to save memory (the next request wakes it)"),
        Some(_) => {
            println!("Kubernetes: running, API at https://127.0.0.1:{}, context {CONTEXT}", api_port()?);
            show(&["exec", NAME, "kubectl", "get", "nodes", "-o", "wide"])?;
            show(&["exec", NAME, "kubectl", "get", "pods", "-A", "-o", "wide"])?;
            show(&["exec", NAME, "kubectl", "get", "services", "-A"])?;
        }
    }
    Ok(0)
}

/// The passwords the nodes made for pulling this engine's images (read from their volumes, beside the engine).
pub fn mirror_passwords() -> Vec<String> {
    (1..=MAX_NODES)
        .filter_map(|n| fs::read_to_string(docker_core::volumes::path(&volume_name(n, "node")).join("sasta-mirror.token")).ok())
        .map(|t| t.trim().to_string())
        .filter(|t| t.len() >= 32)
        .collect()
}

fn deploy(args: &[String]) -> Res<i32> {
    let (mut folder, mut only, mut build) = (PathBuf::from("."), vec![], true);
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--skip-build" => build = false,
            "--only" => only = it.next().ok_or("--only needs image names")?.split(',').map(String::from).collect::<Vec<_>>(),
            x if !x.starts_with('-') => folder = x.into(),
            _ => return Err(format!("unknown option {a:?}
{USAGE}").into()),
        }
    }
    let file = folder.join("skaffold.yaml");
    let project = kube_deploy::parse(&fs::read_to_string(&file).map_err(|e| format!("{}: {e}", file.display()))?, &folder)?;
    if let Some(unknown) = only.iter().find(|n| !project.images.iter().any(|i| i.name == **n)) {
        return Err(format!("{unknown} is not an image of {}", file.display()).into());
    }
    require_running()?;
    let chosen: Vec<_> = project.images.iter().filter(|i| build && (only.is_empty() || only.contains(&i.name))).collect();
    for (n, image) in chosen.iter().enumerate() {
        println!("--- [{}/{}] building {}", n + 1, chosen.len(), image.name);
        let (context, dockerfile) = (image.context.to_string_lossy(), image.dockerfile.to_string_lossy());
        show(&["build", "-t", &image.name, "-f", &dockerfile, &context])?;
    }
    if !project.manifests.is_empty() {
        println!("--- applying {} manifest files", project.manifests.len());
        let mut a = vec!["apply".to_string()];
        for m in &project.manifests {
            a.extend(["-f".into(), m.to_string_lossy().into_owned()]);
        }
        let code = kubectl(&a)?;
        if code != 0 {
            return Ok(code);
        }
    }
    println!("Deployed. Watch with `docker kubectl get pods -w`.");
    Ok(0)
}

/// Pods run from each node's own image store, so a local image has to be copied into all of them.
fn load(images: &[String]) -> Res<i32> {
    if images.is_empty() {
        return Err("usage: docker kubernetes load <image>...".into());
    }
    require_running()?;
    let running: Vec<String> = nodes()?.iter().filter(|n| n.running).map(|n| node_name(n.n)).collect();
    import(images, &running)?;
    let mut all = loaded_images()?;
    for i in images {
        if !all.contains(i) {
            all.push(i.clone());
        }
    }
    output(&["exec", NAME, "kubectl", "annotate", "node", NAME, "--overwrite", &format!("{LOADED}={}", all.join(" "))])?;
    println!("Loaded. In pod specs use the same name, with `imagePullPolicy: IfNotPresent` for a :latest tag.");
    Ok(0)
}

fn loaded_images() -> Res<Vec<String>> {
    let path = format!("jsonpath={{.metadata.annotations.{}}}", LOADED.replace('.', "\\."));
    Ok(output(&["exec", NAME, "kubectl", "get", "node", NAME, "-o", &path])?.split_whitespace().map(String::from).collect())
}

/// Copy images from the engine into the image store of each of `targets`.
fn import(images: &[String], targets: &[String]) -> Res {
    // in the current directory: on Windows and macOS the VM can read it there
    let tar = PathBuf::from(format!(".sasta-k8s-{}.tar", std::process::id()));
    let result = (|| -> Res {
        let mut save = vec!["save", "-o", tar.to_str().unwrap_or_default()];
        save.extend(images.iter().map(String::as_str));
        output(&save)?;
        for name in targets {
            println!("Loading {} into {name}", images.join(", "));
            let status = docker(&["exec", "-i", name, "ctr", "-n", "k8s.io", "images", "import", "-"])?.stdin(fs::File::open(&tar)?).stdout(Stdio::null()).status()?;
            if !status.success() {
                return Err(format!("{name} could not import the image").into());
            }
        }
        Ok(())
    })();
    let _ = fs::remove_file(&tar);
    result
}

/// `-f app.yaml` names a file on this computer, which the cluster cannot see: send its text on stdin instead.
fn local_files(args: &[String]) -> Res<(Vec<String>, Option<String>)> {
    let takes_files = args.iter().any(|a| matches!(a.as_str(), "apply" | "create" | "delete" | "replace" | "diff" | "get" | "describe"));
    let mut out = vec![];
    let mut text: Option<String> = None;
    let mut it = args.iter().peekable();
    while let Some(a) = it.next() {
        if a == "--" {
            out.push(a.clone());
            out.extend(it.cloned());
            break;
        }
        let file = match a.as_str() {
            "-f" | "--filename" if takes_files => it.next().cloned(),
            _ => a.strip_prefix("--filename=").or_else(|| a.strip_prefix("-f=")).filter(|_| takes_files).map(String::from),
        };
        let Some(file) = file else {
            out.push(a.clone());
            continue;
        };
        if file == "-" || file.contains("://") {
            out.extend(["-f".into(), file]);
            continue;
        }
        if Path::new(&file).is_dir() {
            return Err(format!("{file} is a folder: pass its files one by one with -f, or use your own kubectl").into());
        }
        let body = fs::read_to_string(&file).map_err(|e| format!("{file}: {e}"))?;
        match &mut text {
            // several files become one stream of documents
            Some(t) => {
                t.push_str("\n---\n");
                t.push_str(&body);
            }
            None => {
                text = Some(body);
                out.extend(["-f".into(), "-".into()]);
            }
        }
    }
    Ok((out, text))
}

fn kubectl(args: &[String]) -> Res<i32> {
    if args.iter().any(|a| a == "port-forward") {
        return Err("port-forward would listen inside the cluster: use your own kubectl (`kubectl --context sasta-docker port-forward ...`), or a LoadBalancer service".into());
    }
    let (args, text) = local_files(args)?;
    require_running()?;
    wake();
    // a long `logs -f` runs inside the node, where no connection shows that somebody is there
    std::thread::spawn(|| loop {
        thread::sleep(Duration::from_secs(30));
        wake();
    });
    let tty = args.first().is_some_and(|a| a == "exec" || a == "attach" || a == "run" || a == "edit")
        && args.iter().take_while(|a| *a != "--").any(|a| matches!(a.as_str(), "-it" | "-ti" | "-t" | "--tty"))
        || args.first().is_some_and(|a| a == "edit");
    let mut c = docker(&["exec", if tty { "-it" } else { "-i" }, NAME, "kubectl"])?;
    c.args(&args);
    let status = match text {
        Some(t) => {
            let mut child = c.stdin(Stdio::piped()).spawn()?;
            if let Some(mut pipe) = child.stdin.take() {
                pipe.write_all(t.as_bytes())?;
            }
            child.wait()?
        }
        None => c.status()?,
    };
    Ok(status.code().unwrap_or(1))
}

// ---- kubeconfig

fn cluster_config(port: u16) -> Res<String> {
    require_running()?;
    let raw = output(&["exec", NAME, "cat", "/etc/rancher/k3s/k3s.yaml"])?;
    rename(&raw, port)
}

/// k3s calls everything "default": give it our name and the published port.
fn rename(raw: &str, port: u16) -> Res<String> {
    let mut v: Value = serde_yaml::from_str(raw)?;
    for list in ["clusters", "users", "contexts"] {
        let item = v.get_mut(list).and_then(|l| l.get_mut(0)).ok_or("unexpected kubeconfig from the cluster")?;
        item["name"] = CONTEXT.into();
    }
    v["clusters"][0]["cluster"]["server"] = format!("https://127.0.0.1:{port}").into();
    v["contexts"][0]["context"]["cluster"] = CONTEXT.into();
    v["contexts"][0]["context"]["user"] = CONTEXT.into();
    v["current-context"] = CONTEXT.into();
    Ok(serde_yaml::to_string(&v)?)
}

/// Take our cluster out of the user's kubeconfig (other clusters stay).
pub fn forget_kubeconfig() -> Res {
    let path = kubeconfig_path()?;
    if path.is_file() {
        edit_config(&path, remove)?;
    }
    Ok(())
}

fn kubeconfig_path() -> Res<PathBuf> {
    if let Some(list) = std::env::var_os("KUBECONFIG")
        && let Some(first) = std::env::split_paths(&list).find(|p| !p.as_os_str().is_empty())
    {
        return Ok(first);
    }
    let home = std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).ok_or("cannot find your home folder")?;
    Ok(PathBuf::from(home).join(".kube").join("config"))
}

/// Rewrite the kubeconfig, keeping a copy of what was there (`config.sasta-backup`).
fn edit_config(path: &Path, change: impl FnOnce(Option<&str>) -> Res<String>) -> Res {
    let old = match fs::read_to_string(path) {
        Ok(t) => Some(t),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
        Err(e) => return Err(format!("{}: {e}", path.display()).into()),
    };
    let new = change(old.as_deref()).map_err(|e| format!("{}: {e} (left unchanged)", path.display()))?;
    if old.as_ref() == Some(&new) {
        return Ok(());
    }
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    if old.is_some() {
        let mut backup = path.as_os_str().to_owned();
        backup.push(".sasta-backup");
        fs::copy(path, backup)?;
    }
    let mut o = fs::OpenOptions::new();
    o.write(true).create(true).truncate(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut o, 0o600); // it holds the admin key
    o.open(path)?.write_all(new.as_bytes())?;
    Ok(())
}

fn parse_config(old: Option<&str>) -> Res<Value> {
    let v: Value = match old {
        Some(t) => serde_yaml::from_str(t)?,
        None => Value::Null,
    };
    Ok(match v {
        Value::Null => {
            let mut m = Mapping::new();
            m.insert("apiVersion".into(), "v1".into());
            m.insert("kind".into(), "Config".into());
            Value::Mapping(m)
        }
        Value::Mapping(_) => v,
        _ => return Err("not a kubeconfig".into()),
    })
}

/// The entries of `list` that are not ours.
fn others(v: &Value, list: &str) -> Vec<Value> {
    v.get(list).and_then(Value::as_sequence).map(|s| s.iter().filter(|e| e.get("name").and_then(Value::as_str) != Some(CONTEXT)).cloned().collect()).unwrap_or_default()
}

/// Put our cluster into the user's kubeconfig and make it current; everything else stays.
fn merge(old: Option<&str>, ours: &str) -> Res<String> {
    let mut v = parse_config(old)?;
    let new: Value = serde_yaml::from_str(ours)?;
    let was = previous(&v);
    for list in ["clusters", "users", "contexts"] {
        let mut items = others(&v, list);
        items.extend(new[list].as_sequence().cloned().unwrap_or_default());
        v[list] = Value::Sequence(items);
    }
    // what was current before us, for `disable`: kept in our context's own entry (as minikube keeps its notes)
    let before = match v.get("current-context").and_then(Value::as_str) {
        Some(CONTEXT) => was.unwrap_or_default(),
        c => c.unwrap_or_default().to_string(),
    };
    if let Some(c) = v["contexts"].as_sequence_mut().and_then(|l| l.last_mut()) {
        c["context"]["extensions"] = serde_yaml::from_str(&format!("[{{name: {CONTEXT}, extension: {{previous: {}}}}}]", serde_json::to_string(&before)?))?;
    }
    v["current-context"] = CONTEXT.into();
    Ok(serde_yaml::to_string(&v)?)
}

/// The context that was current when ours was added.
fn previous(v: &Value) -> Option<String> {
    let ours = v.get("contexts")?.as_sequence()?.iter().find(|c| c["name"] == CONTEXT)?;
    Some(ours["context"]["extensions"].get(0)?["extension"]["previous"].as_str()?.to_string())
}

/// Take our cluster out again.
fn remove(old: Option<&str>) -> Res<String> {
    let mut v = parse_config(old)?;
    let ours = |v: &Value, list: &str| v.get(list).and_then(Value::as_sequence).map_or(0, Vec::len) > others(v, list).len();
    if let Some(text) = old
        && !["clusters", "users", "contexts"].iter().any(|l| ours(&v, l))
    {
        return Ok(text.to_string()); // nothing of ours in it: leave the file exactly as it is
    }
    let was = previous(&v);
    for list in ["clusters", "users", "contexts"] {
        v[list] = Value::Sequence(others(&v, list));
    }
    if v.get("current-context").and_then(Value::as_str) == Some(CONTEXT) {
        let there = was.filter(|w| v["contexts"].as_sequence().is_some_and(|l| l.iter().any(|c| c["name"] == w.as_str())));
        v["current-context"] = there.unwrap_or_default().into();
    }
    Ok(serde_yaml::to_string(&v)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    const K3S: &str = "apiVersion: v1
kind: Config
clusters: [{name: default, cluster: {server: 'https://127.0.0.1:6443', certificate-authority-data: QQ==}}]
users: [{name: default, user: {client-key-data: Qg==}}]
contexts: [{name: default, context: {cluster: default, user: default}}]
current-context: default
";

    #[test]
    fn kubeconfig_keeps_other_clusters_and_can_be_undone() {
        let mine = "apiVersion: v1\nkind: Config\nclusters: [{name: prod, cluster: {server: x}}]\ncontexts: [{name: prod, context: {cluster: prod}}]\nusers: []\ncurrent-context: prod\n";
        let ours = rename(K3S, 7443).unwrap();
        // merging twice does not duplicate us
        let once = merge(Some(mine), &ours).unwrap();
        let v: Value = serde_yaml::from_str(&merge(Some(&once), &ours).unwrap()).unwrap();
        assert_eq!(v["clusters"].as_sequence().unwrap().len(), 2);
        assert_eq!(v["clusters"][1]["cluster"]["server"], Value::from("https://127.0.0.1:7443"));
        assert_eq!(v["contexts"][1]["context"]["user"], Value::from(CONTEXT));
        assert_eq!(v["current-context"], Value::from(CONTEXT));
        let back: Value = serde_yaml::from_str(&remove(Some(&once)).unwrap()).unwrap();
        assert_eq!(back["clusters"].as_sequence().unwrap().len(), 1);
        assert_eq!(back["current-context"], Value::from("prod"), "kubectl points where it did before");
        let twice: Value = serde_yaml::from_str(&remove(Some(&serde_yaml::to_string(&v).unwrap())).unwrap()).unwrap();
        assert_eq!(twice["current-context"], Value::from("prod"), "also after enabling twice");
        // a file without our cluster is not even reformatted
        assert_eq!(remove(Some(mine)).unwrap(), mine);
        assert!(merge(Some("- not a config"), &ours).is_err());
        assert!(merge(None, &ours).unwrap().contains("kind: Config"));
    }

    #[test]
    fn kubectl_files_travel_on_stdin() {
        let dir = std::env::temp_dir().join(format!("sasta-k8s-test-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let (a, b) = (dir.join("a.yaml"), dir.join("b.yaml"));
        fs::write(&a, "kind: A").unwrap();
        fs::write(&b, "kind: B").unwrap();
        let s = |v: &[&str]| v.iter().map(|x| x.to_string()).collect::<Vec<_>>();
        let (args, text) = local_files(&s(&["apply", "-f", a.to_str().unwrap(), &format!("--filename={}", b.display()), "-n", "x"])).unwrap();
        assert_eq!(args, s(&["apply", "-f", "-", "-n", "x"]));
        assert_eq!(text.as_deref(), Some("kind: A\n---\nkind: B"));
        // `logs -f` is "follow", and URLs are the cluster's business
        assert_eq!(local_files(&s(&["logs", "-f", "web"])).unwrap(), (s(&["logs", "-f", "web"]), None));
        assert_eq!(local_files(&s(&["apply", "-f", "https://x/y.yaml"])).unwrap().1, None);
        assert!(local_files(&s(&["apply", "-f", "nope.yaml"])).is_err());
        fs::remove_dir_all(dir).unwrap();
    }

    fn args(v: &[&str]) -> Vec<String> {
        v.iter().map(|x| x.to_string()).collect()
    }

    #[test]
    fn nodes_are_privileged_keep_their_data_and_join_the_first() {
        let o = options(&args(&["-p", "8080:80", "--nodes=3", "--version", "v1.36.6+k3s1"])).unwrap();
        assert_eq!((o.nodes, o.image.as_deref()), (Some(3), Some("rancher/k3s:v1.36.6-k3s1")));
        assert_eq!(image_of("1.35.10"), "rancher/k3s:v1.35.10-k3s1");
        assert!(options(&args(&["--nodes", "0"])).is_err() && options(&args(&["--nodes", "11"])).is_err());
        let server = run_args(1, IMAGE, &o, &server_command(Addons::default(), false), None, None);
        let worker = run_args(2, IMAGE, &o, "", Some("t0k"), node_address(docker_core::networks::DEFAULT_SUBNET, 2));
        assert!(worker.join(" ").contains("--ip 172.30.255.242"));
        assert_eq!(node_address(Subnet::parse("10.5.0.0/29").unwrap(), 1), None);
        let (s, w) = (server.join(" "), worker.join(" "));
        assert!(s.contains("sasta-mirror.token") && s.contains("configs:") && w.contains("sasta-mirror.token"));
        assert!(s.contains("--privileged") && s.contains("-p 127.0.0.1:6443:6443 -p 8080:80") && s.contains("sasta-k8s-server:/var/lib/rancher/k3s") && s.contains("k3s server"));
        assert!(w.contains("--name sasta-kubernetes-2") && w.contains("sasta-k8s-2-server:/var/lib/rancher/k3s") && w.contains("K3S_TOKEN=t0k") && w.contains("k3s agent") && !w.contains(":6443:6443"));
        for a in [server, worker] {
            assert!(matches!(docker_core::cli::parse(a), Ok(docker_core::cli::Command::Run(_))));
        }
    }

    #[test]
    fn add_ons_and_version_are_off_by_default_and_remembered() {
        let off = server_command(Addons::default(), false);
        assert!(off.contains("--disable=servicelb"));
        let removed = server_command(Addons::default(), true);
        assert!(removed.contains("--disable=traefik") && !removed.contains("helm"), "{removed}");
        assert!(off.contains("--disable=traefik") && off.contains("--disable-helm-controller") && off.contains("--disable=metrics-server"));
        let nginx = server_command(Addons { ingress: Ingress::Nginx, metrics: true }, false);
        assert!(nginx.contains("--disable=traefik") && !nginx.contains("kubernetesIngressNGINX"));
        let on = server_command(Addons { ingress: Ingress::Traefik, metrics: true }, false);
        assert!(!on.contains("--disable=traefik") && !on.contains("--disable=metrics-server"), "{on}");
        assert!(on.contains("gp3") && on.contains("kubernetesIngressNGINX") && !off.contains("kubernetesIngressNGINX"));
        let v = args(&[INGRESS, "sasta-k8s-opt-version-v1.36.6-k3s1", "sasta-k8s-node"]);
        assert_eq!(remembered_addons(&v), Addons { ingress: Ingress::Nginx, metrics: true });
        assert_eq!(remembered_addons(&args(&[TRAEFIK_INGRESS])).ingress, Ingress::Traefik);
        assert_eq!(options(&args(&["--ingress=traefik"])).unwrap().ingress, Some(Ingress::Traefik));
        assert!(options(&args(&["--ingress=apache"])).is_err());
        assert!(!remembered_addons(&args(&[NO_METRICS])).metrics);
        assert!(!Addons::default().metrics); // the type's default is "nothing extra"; `enable` decides from the volumes
        assert_eq!(remembered_image(&v).as_deref(), Some("rancher/k3s:v1.36.6-k3s1"));
        let o = options(&args(&["--ingress", "--no-metrics"])).unwrap();
        assert_eq!((o.ingress, o.metrics), (Some(Ingress::Nginx), Some(false)));
    }

    #[test]
    fn ready_has_to_last() {
        let (t, s) = (Instant::now(), Duration::from_secs);
        let mut w = Steady::new(s(10));
        assert!(!w.see(true, t) && !w.see(true, t + s(6)) && !w.see(false, t + s(8)));
        assert!(!w.see(true, t + s(10)) && w.see(true, t + s(20)));
        assert!(Steady::new(Duration::ZERO).see(true, t));
    }

    #[test]
    fn nodes_are_told_from_other_containers() {
        let list = "sasta-kubernetes-3|exited|k\nweb|running|nginx\nsasta-kubernetes|running|k\nsasta-kubernetes-old|running|k\n";
        assert_eq!(parse_nodes(list).iter().map(|n| (n.n, n.running)).collect::<Vec<_>>(), [(1, true), (3, false)]);
        assert_eq!(remembered_nodes(&args(&["sasta-k8s-node", "sasta-k8s-3-node"])), 3);
        assert_eq!(remembered_nodes(&[]), 1);
        assert_eq!(ready_count("a Ready control-plane 1m v1\nb NotReady <none> 1m v1\nc Ready,SchedulingDisabled <none> 1m v1"), 2);
    }
}
