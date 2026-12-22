//! `docker compose`: a compose file -> networks, volumes and containers, using the same engine as `docker run`.
//! Supported service keys: image, build, command, entrypoint, environment, ports, volumes, depends_on
//! (including `condition: service_healthy`), networks, restart, container_name, healthcheck, cap_add, cap_drop, security_opt,
//! privileged, mem_limit, working_dir, user. Anything else is reported and ignored.
use crate::commands;
use docker_core::{
    cli::{BuildArgs, ComposeArgs, ComposeSub, Config, Network, Port, Restart, Volume},
    networks, platform, registry, volumes,
};
use docker_image::{dockerfile::{parse_duration, subst, words}, Health, Reference, Store};
use serde::Deserialize;
use serde_yaml::Value;
use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    error::Error,
    fs, io::{Read, Seek, SeekFrom},
    path::{Path, PathBuf},
    thread,
    time::{Duration, Instant},
};

#[path = "compose_more.rs"]
mod more;
#[path = "compose_try.rs"]
mod sandbox;
pub use sandbox::{missing_env_files, only_databases, sandbox, Wishes};

type Res<T = ()> = Result<T, Box<dyn Error>>;

#[derive(Deserialize, Default)]
#[serde(default)]
struct File {
    name: Option<String>,
    services: BTreeMap<String, Service>,
    volumes: BTreeMap<String, Value>,
    networks: BTreeMap<String, Value>,
    secrets: BTreeMap<String, Value>,
    configs: BTreeMap<String, Value>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct Service {
    image: Option<String>,
    build: Option<Value>,
    command: Option<Value>,
    entrypoint: Option<Value>,
    environment: Option<Value>,
    env_file: Option<Value>,
    hostname: Option<String>,
    /// `["name:ip", ...]` or `{name: ip}`.
    extra_hosts: Option<Value>,
    /// `["k=v", ...]` or `{k: v}`.
    labels: Option<Value>,
    dns: Option<Value>,
    init: bool,
    read_only: bool,
    /// `{nofile: 1024}` or `{nofile: {soft: 1024, hard: 2048}}`.
    ulimits: Option<Value>,
    tmpfs: Option<Value>,
    shm_size: Option<Value>,
    cpus: Option<Value>,
    ports: Vec<Value>,
    volumes: Vec<Value>,
    depends_on: Option<Value>,
    networks: Option<Value>,
    restart: Option<String>,
    container_name: Option<String>,
    healthcheck: Option<Value>,
    cap_add: Vec<String>,
    cap_drop: Vec<String>,
    security_opt: Vec<String>,
    privileged: bool,
    mem_limit: Option<Value>,
    working_dir: Option<String>,
    user: Option<String>,
    /// Only read by `docker stack deploy` (see `stack_services`).
    deploy: Option<Value>,
    /// `secrets:` / `configs:` of the service: names, or `{source, target}`; mounted read-only (`/run/secrets/<name>`, `/<name>`).
    secrets: Option<Value>,
    configs: Option<Value>,
    /// The service only starts when one of these profiles is on (`--profile`, COMPOSE_PROFILES) or it is named.
    profiles: Vec<String>,
    #[serde(flatten)]
    extra: BTreeMap<String, Value>,
}

/// A compose file loaded for a project.
struct Project {
    name: String,
    dir: PathBuf,
    file: File,
    /// The merged, interpolated document (what `compose config` prints).
    raw: Value,
    /// Profiles that are switched on.
    profiles: Vec<String>,
}

fn find_file(arg: &Option<String>) -> Res<PathBuf> {
    if let Some(f) = arg {
        return Ok(PathBuf::from(f));
    }
    ["compose.yaml", "compose.yml", "docker-compose.yaml", "docker-compose.yml"]
        .iter()
        .map(PathBuf::from)
        .find(|p| p.is_file())
        .ok_or_else(|| "no compose file found (compose.yaml, docker-compose.yml); use -f".into())
}

/// `${VAR}` / `${VAR:-default}` from the environment, the `--env-file`s and a `.env` file next to the compose file.
fn interpolate(text: &str, dir: &Path, env_files: &[PathBuf]) -> String {
    let mut vars: HashMap<String, String> = std::env::vars().collect();
    let defaults = [dir.join(".env")];
    for f in if env_files.is_empty() { &defaults[..] } else { env_files } {
        if let Ok(env) = fs::read_to_string(f) {
            for kv in docker_core::env::parse_env_file(&env) {
                if let Some((k, v)) = kv.split_once('=') {
                    vars.entry(k.trim().to_string()).or_insert_with(|| v.to_string());
                }
            }
        }
    }
    // `$$` is an escaped `$` (`command: echo $$HOME` must reach the container as `$HOME`)
    text.lines()
        .map(|l| if l.trim_start().starts_with('#') { l.to_string() } else { subst(&l.replace("$$", "\u{0}"), &vars).replace('\u{0}', "$") })
        .collect::<Vec<_>>()
        .join("\n")
}

/// `dir.join(rel)` without the `.` components (`./site` -> `<dir>/site`).
fn clean_join(dir: &Path, rel: &Path) -> PathBuf {
    rel.components().filter(|c| !matches!(c, std::path::Component::CurDir)).fold(dir.to_path_buf(), |acc, c| acc.join(c))
}

fn sanitize(s: &str) -> String {
    let t: String = s.to_lowercase().chars().filter(|c| c.is_ascii_alphanumeric() || "_-".contains(*c)).collect();
    t.trim_start_matches(['_', '-']).to_string()
}

/// Merge a later compose file over an earlier one (`-f a.yml -f b.yml`, `docker-compose.override.yml`): mappings merge
/// key by key, lists of things that add up (ports, volumes, env_file, ...) are combined, everything else is replaced.
fn merge(base: Value, over: Value, key: &str) -> Value {
    const ADDITIVE: &[&str] = &["ports", "expose", "volumes", "env_file", "dns", "dns_search", "extra_hosts", "cap_add", "cap_drop", "tmpfs", "profiles", "devices", "security_opt"];
    match (base, over) {
        (Value::Null, o) => o,
        (b, Value::Null) => b,
        (Value::Mapping(mut b), Value::Mapping(o)) => {
            for (k, v) in o {
                let name = scalar(&k).unwrap_or_default();
                let merged = match b.remove(&k) {
                    Some(old) => merge(old, v, &name),
                    None => v,
                };
                b.insert(k, merged);
            }
            Value::Mapping(b)
        }
        (Value::Sequence(mut b), Value::Sequence(o)) if ADDITIVE.contains(&key) => {
            // a later volume or port for the same target replaces the earlier one
            let target = |v: &Value| match v {
                Value::Mapping(_) => v.get("target").and_then(scalar),
                other => scalar(other).map(|s| s.split(':').nth(1).map(String::from).unwrap_or(s)),
            };
            for item in o {
                if key == "volumes" || key == "ports" {
                    if let Some(t) = target(&item) {
                        b.retain(|x| target(x).as_deref() != Some(t.as_str()));
                    }
                } else {
                    b.retain(|x| *x != item);
                }
                b.push(item);
            }
            Value::Sequence(b)
        }
        (_, o) => o,
    }
}

const DEFAULT_FILES: [&str; 4] = ["compose.yaml", "compose.yml", "docker-compose.yaml", "docker-compose.yml"];

fn load(args: &ComposeArgs) -> Res<Project> {
    let path = find_file(&args.file)?;
    let abs = fs::canonicalize(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    let dir = match &args.opts.project_dir {
        Some(d) => fs::canonicalize(d).map_err(|e| format!("--project-directory {d}: {e}"))?,
        None => abs.parent().map(Path::to_path_buf).unwrap_or_default(),
    };
    let mut files = vec![abs.clone()];
    for f in &args.opts.more_files {
        files.push(fs::canonicalize(f).map_err(|e| format!("{f}: {e}"))?);
    }
    // like Docker: next to a default-named file, `<name>.override.<ext>` is merged in automatically
    if args.opts.more_files.is_empty()
        && let Some(name) = abs.file_name().and_then(|n| n.to_str())
        && DEFAULT_FILES.contains(&name)
    {
        let (stem, ext) = name.rsplit_once('.').unwrap_or((name, "yml"));
        for e in [ext, if ext == "yml" { "yaml" } else { "yml" }] {
            let ov = abs.with_file_name(format!("{stem}.override.{e}"));
            if ov.is_file() {
                files.push(ov);
                break;
            }
        }
    }
    let env_files: Vec<PathBuf> = args.opts.env_files.iter().map(PathBuf::from).collect();
    let mut raw = Value::Null;
    for f in &files {
        let text = interpolate(&fs::read_to_string(f).map_err(|e| format!("{}: {e}", f.display()))?, &dir, &env_files);
        // YAML anchors with merge keys (`<<: *defaults`) are common in real compose files
        let mut doc: Value = serde_yaml::from_str(&text).map_err(|e| format!("{}: {e}", f.display()))?;
        doc.apply_merge().map_err(|e| format!("{}: {e}", f.display()))?;
        raw = merge(raw, doc, "");
    }
    let file: File = serde_yaml::from_value(raw.clone()).map_err(|e| format!("{}: {e}", path.display()))?;
    let name = args
        .project
        .clone()
        .or_else(|| std::env::var("COMPOSE_PROJECT_NAME").ok())
        .or_else(|| file.name.clone())
        .or_else(|| dir.file_name().map(|n| sanitize(&n.to_string_lossy())))
        .filter(|n| !n.is_empty())
        .ok_or("cannot work out a project name; use -p")?;
    if file.services.is_empty() {
        return Err("the compose file has no services".into());
    }
    let mut profiles = args.opts.profiles.clone();
    profiles.extend(std::env::var("COMPOSE_PROFILES").unwrap_or_default().split(',').filter(|p| !p.is_empty()).map(String::from));
    Ok(Project { name, dir, file, raw, profiles })
}

fn string_list(v: &Value) -> Vec<String> {
    match v {
        Value::Sequence(s) => s.iter().filter_map(scalar).collect(),
        other => scalar(other).into_iter().collect(),
    }
}

fn scalar(v: &Value) -> Option<String> {
    match v {
        Value::String(s) => Some(s.clone()),
        Value::Number(n) => Some(n.to_string()),
        Value::Bool(b) => Some(b.to_string()),
        _ => None,
    }
}

/// `command:` / `entrypoint:` as an argv (a string is split like a shell would).
fn argv(v: &Value) -> Res<Vec<String>> {
    match v {
        Value::String(s) => Ok(words(s).map_err(|e| e.to_string())?),
        Value::Sequence(_) => Ok(string_list(v)),
        _ => Err("expected a string or a list".into()),
    }
}

fn environment(v: &Value) -> Vec<String> {
    match v {
        Value::Mapping(m) => m
            .iter()
            .filter_map(|(k, v)| {
                let k = scalar(k)?;
                Some(match v {
                    Value::Null => k, // pass the host's value through
                    other => format!("{k}={}", scalar(other).unwrap_or_default()),
                })
            })
            .collect(),
        other => string_list(other),
    }
}

/// `env_file:` as (path, required) pairs: a path, a list of paths, or a list of `{path, required}`.
fn env_files(v: &Value) -> Vec<(String, bool)> {
    let one = |x: &Value| match x {
        Value::Mapping(_) => x.get("path").and_then(scalar).map(|p| (p, x.get("required").and_then(Value::as_bool).unwrap_or(true))),
        other => scalar(other).map(|p| (p, true)),
    };
    match v {
        Value::Sequence(s) => s.iter().filter_map(one).collect(),
        other => one(other).into_iter().collect(),
    }
}

/// `ulimits:` as `name=soft:hard` entries.
fn ulimits(v: &Value) -> Vec<String> {
    let Value::Mapping(m) = v else { return vec![] };
    m.iter()
        .filter_map(|(k, v)| {
            let name = scalar(k)?;
            Some(match v {
                Value::Mapping(_) => format!("{name}={}:{}", v.get("soft").and_then(scalar)?, v.get("hard").and_then(scalar)?),
                other => format!("{name}={}", scalar(other)?),
            })
        })
        .collect()
}

/// `extra_hosts:` as `name:ip` entries: a list (`"name:ip"` or `"name=ip"`) or a mapping.
fn extra_hosts(v: &Value) -> Vec<String> {
    match v {
        Value::Mapping(m) => m.iter().filter_map(|(k, v)| Some(format!("{}:{}", scalar(k)?, scalar(v)?))).collect(),
        other => string_list(other).into_iter().map(|s| s.replacen('=', ":", 1)).collect(),
    }
}

/// A `volumes:` entry of a service as `source:target[:ro]`; the long form is `{type, source, target, read_only}`.
fn volume_str(v: &Value) -> Res<String> {
    match v {
        Value::Mapping(_) => {
            let get = |k: &str| v.get(k).and_then(scalar);
            let target = get("target").ok_or("a volume needs a target")?;
            let kind = get("type").unwrap_or_else(|| "volume".into());
            if kind == "tmpfs" {
                return Err("tmpfs volumes are not supported yet".into());
            }
            let source = get("source").ok_or("a volume needs a source")?;
            Ok(format!("{source}:{target}{}", if v.get("read_only").and_then(Value::as_bool).unwrap_or(false) { ":ro" } else { "" }))
        }
        other => scalar(other).ok_or_else(|| "unsupported volume entry".into()),
    }
}

fn mem_mb(v: &Value) -> Res<u64> {
    let s = scalar(v).ok_or("mem_limit must be a number or like 512m")?.to_lowercase();
    let (num, mult) = match s.trim_end_matches('b').chars().last() {
        Some('k') => (&s[..s.trim_end_matches('b').len() - 1], 1.0 / 1024.0),
        Some('m') => (&s[..s.trim_end_matches('b').len() - 1], 1.0),
        Some('g') => (&s[..s.trim_end_matches('b').len() - 1], 1024.0),
        _ => (s.trim_end_matches('b'), 1.0 / (1024.0 * 1024.0)),
    };
    let mb = (num.trim().parse::<f64>().map_err(|_| format!("bad mem_limit {s:?}"))? * mult).ceil() as u64;
    Ok(mb.max(1))
}

/// A `ports:` entry: `"8080:80"`, `"127.0.0.1:8080:80"`, `"5353:53/udp"`, `"8000-8010:8000-8010"`, `"80"` (a free host port is
/// picked) or the long form `{target, published, protocol, host_ip}`.
fn port(v: &Value) -> Res<Vec<Port>> {
    let spec = match v {
        Value::Mapping(_) => {
            let target = v.get("target").and_then(scalar).ok_or("a port needs a target")?;
            let proto = v.get("protocol").and_then(scalar).unwrap_or_else(|| "tcp".into());
            match v.get("published").and_then(scalar) {
                Some(p) => format!("{}{p}:{target}/{proto}", v.get("host_ip").and_then(scalar).map(|i| format!("{i}:")).unwrap_or_default()),
                None => format!("{target}/{proto}"),
            }
        }
        other => scalar(other).ok_or("unsupported port entry")?,
    };
    let (main, proto) = spec.split_once('/').unwrap_or((spec.as_str(), "tcp"));
    if let Ok(container) = main.parse::<u16>() {
        // only the container port: Docker publishes it on a random host port
        let udp = proto == "udp";
        let host = if udp { std::net::UdpSocket::bind(("0.0.0.0", 0))?.local_addr()?.port() } else { std::net::TcpListener::bind(("0.0.0.0", 0))?.local_addr()?.port() };
        return Ok(vec![Port { host_ip: None, host, container, udp }]);
    }
    Ok(Port::parse_all(&spec)?)
}

/// The `security_opt:` entries this engine knows (compose writes `:` where the command line has `=`); others are skipped with a warning.
fn security_opts(service: &str, opts: &[String]) -> Vec<String> {
    let (known, other): (Vec<String>, Vec<String>) = opts.iter().map(|o| o.replacen(':', "=", 1)).partition(|o| ["no-new-privileges", "no-new-privileges=true", "seccomp=unconfined"].contains(&o.as_str()));
    if !other.is_empty() {
        eprintln!("warning: service {service}: ignoring security_opt {}", other.join(", "));
    }
    known
}

fn health(v: &Value) -> Res<Option<Health>> {
    if v.get("disable").and_then(Value::as_bool) == Some(true) {
        return Ok(None);
    }
    let test = match v.get("test") {
        Some(Value::String(s)) => vec!["/bin/sh".into(), "-c".into(), s.clone()],
        Some(t @ Value::Sequence(_)) => {
            let l = string_list(t);
            match l.first().map(String::as_str) {
                Some("CMD-SHELL") => vec!["/bin/sh".into(), "-c".into(), l[1..].join(" ")],
                Some("CMD") => l[1..].to_vec(),
                Some("NONE") => return Ok(None),
                _ => l,
            }
        }
        _ => return Err("healthcheck needs a test".into()),
    };
    let mut h = Health::new(test);
    let secs = |k: &str, d: u64| v.get(k).and_then(scalar).map(|s| parse_duration(&s).ok_or(format!("bad {k}"))).transpose().map(|o| o.unwrap_or(d));
    h.interval_s = secs("interval", h.interval_s)?;
    h.timeout_s = secs("timeout", h.timeout_s)?;
    h.start_period_s = secs("start_period", 0)?;
    h.retries = v.get("retries").and_then(Value::as_u64).map_or(h.retries, |n| n as u32);
    Ok(Some(h))
}

/// The container a service becomes, plus the image it needs and what must be running first.
struct Plan {
    service: String,
    container: String,
    cfg: Config,
    build: Option<BuildArgs>,
    deps: Vec<(String, bool)>, // (service, wait until healthy)
}

fn container_name(p: &Project, svc: &str, s: &Service) -> String {
    s.container_name.clone().unwrap_or_else(|| format!("{}-{svc}-1", p.name))
}

fn plan(p: &Project, name: &str, s: &Service) -> Res<Plan> {
    let net_of = |n: &str| if n == "default" || !p.file.networks.contains_key(n) { format!("{}_default", p.name) } else { format!("{}_{n}", p.name) };
    let network = match &s.networks {
        Some(Value::Mapping(m)) => m.keys().filter_map(scalar).next().map(|n| net_of(&n)),
        Some(v) => string_list(v).first().map(|n| net_of(n)),
        None => None,
    }
    .unwrap_or_else(|| net_of("default"));

    let aliases = s.networks.as_ref().and_then(Value::as_mapping).into_iter().flat_map(|m| m.values()).filter_map(|n| n.get("aliases")).flat_map(string_list);

    let mut cfg = Config {
        detach: true,
        name: Some(container_name(p, name, s)),
        network: Some(Network::Bridge),
        network_name: Some(network),
        aliases: std::iter::once(name.to_string()).chain(aliases).collect(),
        cap_add: s.cap_add.clone(),
        cap_drop: s.cap_drop.clone(),
        security_opt: security_opts(name, &s.security_opt),
        privileged: s.privileged,
        workdir: s.working_dir.clone(),
        user: s.user.clone(),
        hostname: s.hostname.clone(),
        extra_hosts: s.extra_hosts.as_ref().map(extra_hosts).unwrap_or_default(),
        labels: s.labels.as_ref().map(environment).unwrap_or_default(),
        dns: s.dns.as_ref().map(string_list).unwrap_or_default(),
        init: s.init,
        read_only: s.read_only,
        ulimits: s.ulimits.as_ref().map(ulimits).unwrap_or_default(),
        tmpfs: s.tmpfs.as_ref().map(string_list).unwrap_or_default(),
        ..Config::default()
    };
    for (kind, list, top, root) in [("secrets", &s.secrets, &p.file.secrets, "/run/secrets/"), ("configs", &s.configs, &p.file.configs, "/")] {
        for item in list.iter().flat_map(|l| match l {
            Value::Sequence(seq) => seq.clone(),
            other => vec![other.clone()],
        }) {
            let (src, target) = match &item {
                Value::Mapping(_) => (item.get("source").and_then(scalar), item.get("target").and_then(scalar)),
                other => (scalar(other), None),
            };
            let src = src.ok_or_else(|| format!("a {} entry needs a source", kind.trim_end_matches('s')))?;
            let def = top.get(&src);
            let inline = |data: &[u8]| -> Res<PathBuf> {
                let dir = registry::data_dir().join("run").join(format!("compose-{}", p.name)).join(kind);
                fs::create_dir_all(&dir)?;
                fs::write(dir.join(&src), data)?;
                Ok(dir.join(&src))
            };
            let file: PathBuf = if let Some(f) = def.and_then(|d| d.get("file")).and_then(scalar) {
                clean_join(&p.dir, Path::new(&f))
            } else if let Some(v) = def.and_then(|d| d.get("environment")).and_then(scalar).and_then(|var| std::env::var(&var).ok()) {
                inline(v.as_bytes())?
            } else if let Some(c) = def.and_then(|d| d.get("content")).and_then(scalar) {
                inline(c.as_bytes())?
            } else if let Some(path) = crate::swarm::object_path(kind, &src) {
                path // `external: true`, or made with `docker secret create`
            } else {
                return Err(format!("{} {src} is not defined in the compose file and does not exist in the swarm", kind.trim_end_matches('s')).into());
            };
            let dest = match target {
                Some(t) if t.starts_with('/') => t,
                Some(t) => format!("{root}{t}"),
                None => format!("{root}{src}"),
            };
            cfg.volumes.push(Volume { host: file.to_string_lossy().into_owned(), container: dest, ro: true });
        }
    }
    // the labels Docker Compose puts on its containers: `docker ps --filter label=...` and `compose ls` find them by these
    cfg.labels.splice(
        0..0,
        [
            format!("com.docker.compose.project={}", p.name),
            format!("com.docker.compose.service={name}"),
            "com.docker.compose.container-number=1".to_string(),
            "com.docker.compose.oneoff=False".to_string(),
        ],
    );
    if let Some(v) = &s.shm_size {
        cfg.shm_mb = Some(match v {
            Value::Number(n) => docker_core::cli::parse_size_mb(&n.to_string()),
            other => scalar(other).and_then(|t| docker_core::cli::parse_size_mb(&t)),
        }
        .ok_or("shm_size must be a size like 64m")?);
    }
    if let Some(c) = &s.cpus {
        let cpus: f64 = scalar(c).and_then(|t| t.parse().ok()).filter(|c: &f64| *c > 0.0).ok_or("cpus must be a positive number")?;
        cfg.cpu_percent = Some(((cpus * 100.0).round() as u32).max(1));
    }
    if let Some(r) = &s.restart {
        cfg.restart = Restart::parse(r)?;
    }
    if let Some(m) = &s.mem_limit {
        cfg.mem_bytes = Some(mem_mb(m)? << 20);
    }
    // env_file first: `environment:` entries win over it
    for (path, required) in s.env_file.as_ref().map(env_files).unwrap_or_default() {
        let full = clean_join(&p.dir, Path::new(&path));
        match fs::read_to_string(&full) {
            Ok(t) => cfg.env.extend(docker_core::env::parse_env_file(&t)),
            Err(_) if !required => {}
            Err(e) => return Err(format!("env_file {}: {e}", full.display()).into()),
        }
    }
    if let Some(e) = &s.environment {
        cfg.env.extend(environment(e));
    }
    for pv in &s.ports {
        cfg.ports.extend(port(pv)?);
    }
    for v in &s.volumes {
        let v = &volume_str(v).map_err(|e| format!("service {name}: {e}"))?;
        // `- /app/node_modules`: an anonymous volume, kept per service and path
        let anon;
        let v: &str = if v.starts_with('/') && !v.contains(':') {
            anon = format!("{name}_{}:{v}", docker_core::cli::anon_volume_name(v));
            &anon
        } else {
            v
        };
        let (src, rest) = v.split_once(':').ok_or_else(|| format!("service {name}: volume {v:?} needs a destination"))?;
        let host = if src.starts_with('.') || src.starts_with('/') {
            let q = Path::new(src);
            if src.starts_with('/') || q.is_absolute() { src.to_string() } else { clean_join(&p.dir, q).to_string_lossy().into_owned() }
        } else {
            format!("{}_{src}", p.name) // a named volume of this project
        };
        cfg.volumes.push(Volume::parse(&format!("{host}:{rest}"))?);
    }
    if let Some(h) = &s.healthcheck {
        cfg.health = health(h)?;
        cfg.no_healthcheck = cfg.health.is_none();
    }
    let mut command = s.command.as_ref().map(argv).transpose()?.unwrap_or_default();
    if let Some(ep) = &s.entrypoint {
        let mut e = argv(ep)?;
        if !e.is_empty() {
            cfg.entrypoint = Some(e.remove(0));
            e.extend(command);
            command = e; // the rest of the entrypoint list becomes leading arguments
        }
    }
    cfg.cmd = command;

    let build = match &s.build {
        None => None,
        Some(b) => {
            let (context, dockerfile, args) = match b {
                Value::String(c) => (c.clone(), None, vec![]),
                m => (
                    m.get("context").and_then(scalar).unwrap_or_else(|| ".".into()),
                    m.get("dockerfile").and_then(scalar),
                    m.get("args").map(environment).unwrap_or_default().iter().filter_map(|a| a.split_once('=').map(|(k, v)| (k.to_string(), v.to_string()))).collect(),
                ),
            };
            let ctx = clean_join(&p.dir, Path::new(&context));
            Some(BuildArgs {
                tag: format!("{}-{name}", p.name),
                file: dockerfile.map(|d| ctx.join(d).to_string_lossy().into_owned()),
                args,
                target: b.get("target").and_then(scalar),
                context: ctx.to_string_lossy().into_owned(),
                ..BuildArgs::default()
            })
        }
    };
    cfg.target = match (&build, &s.image) {
        (Some(b), _) => b.tag.clone(),
        (None, Some(i)) => i.clone(),
        (None, None) => return Err(format!("service {name} needs an image or a build").into()),
    };
    let deps = match &s.depends_on {
        None => vec![],
        Some(Value::Mapping(m)) => m
            .iter()
            .filter_map(|(k, v)| Some((scalar(k)?, v.get("condition").and_then(Value::as_str) == Some("service_healthy"))))
            .collect(),
        Some(v) => string_list(v).into_iter().map(|d| (d, false)).collect(),
    };
    Ok(Plan { service: name.to_string(), container: container_name(p, name, s), cfg, build, deps })
}

/// Services in dependency order (dependencies first); errors on unknown names and cycles.
fn order(plans: &BTreeMap<String, Plan>) -> Res<Vec<String>> {
    let mut done: Vec<String> = vec![];
    let mut visiting = BTreeSet::new();
    fn visit(n: &str, plans: &BTreeMap<String, Plan>, done: &mut Vec<String>, visiting: &mut BTreeSet<String>) -> Res {
        if done.iter().any(|d| d == n) {
            return Ok(());
        }
        if !visiting.insert(n.to_string()) {
            return Err(format!("dependency cycle involving service {n}").into());
        }
        let p = plans.get(n).ok_or_else(|| format!("depends_on: unknown service {n}"))?;
        for (d, _) in &p.deps {
            visit(d, plans, done, visiting)?;
        }
        visiting.remove(n);
        done.push(n.to_string());
        Ok(())
    }
    for n in plans.keys() {
        visit(n, plans, &mut done, &mut visiting)?;
    }
    Ok(done)
}

fn plans(p: &Project) -> Res<BTreeMap<String, Plan>> {
    for (name, s) in &p.file.services {
        // harmless for a local run: metadata, or behaviour that only matters on a real orchestrator
        const IGNORED: &[&str] = &["stdin_open", "tty", "expose", "logging", "deploy", "init", "stop_grace_period", "platform", "pull_policy", "container_labels"];
        let unknown: Vec<&String> = s.extra.keys().filter(|k| !IGNORED.contains(&k.as_str()) && !k.starts_with("x-")).collect();
        if !unknown.is_empty() {
            eprintln!("warning: service {name}: ignoring unsupported keys: {}", unknown.iter().map(|k| k.as_str()).collect::<Vec<_>>().join(", "));
        }
    }
    let on = |s: &Service| s.profiles.is_empty() || s.profiles.iter().any(|x| p.profiles.contains(x));
    p.file.services.iter().filter(|(_, s)| on(s)).map(|(n, s)| Ok((n.clone(), plan(p, n, s).map_err(|e| format!("service {n}: {e}"))?))).collect()
}

fn project_containers(p: &Project) -> Vec<docker_core::registry::Entry> {
    let names: BTreeSet<String> = p.file.services.iter().map(|(n, s)| container_name(p, n, s)).collect();
    registry::list().into_iter().filter(|e| e.name.as_ref().is_some_and(|n| names.contains(n))).collect()
}

fn wait_healthy(container: &str, secs: u64) -> Res {
    let start = Instant::now();
    loop {
        let e = registry::find(container)?;
        match e.health.as_deref() {
            Some("healthy") => return Ok(()),
            Some("unhealthy") => return Err(format!("{container} is unhealthy").into()),
            None => return Err(format!("{container} has no healthcheck, so `condition: service_healthy` cannot be satisfied").into()),
            _ => {}
        }
        if !e.running() {
            return Err(format!("{container} exited before becoming healthy").into());
        }
        if start.elapsed() > Duration::from_secs(secs) {
            return Err(format!("{container} did not become healthy within {secs}s").into());
        }
        thread::sleep(Duration::from_millis(300));
    }
}

fn ensure_image(store: &Store, plan: &Plan, build: bool) -> Res {
    if let Some(b) = &plan.build {
        if build || store.get(&Reference::parse(&b.tag)?)?.is_none() {
            println!("Building {}", plan.service);
            platform::build(b, &mut |l| println!("  {l}"))?;
        }
    } else if Path::new(&plan.cfg.target).is_dir() || store.get(&Reference::parse(&plan.cfg.target)?)?.is_some() {
        // already here
    } else {
        println!("Pulling {}", plan.cfg.target);
        commands::pull(&plan.cfg.target)?;
    }
    Ok(())
}

fn read_new(path: &Path, offset: &mut u64) -> String {
    let Ok(mut f) = fs::File::open(path) else { return String::new() };
    if f.seek(SeekFrom::Start(*offset)).is_err() {
        return String::new();
    }
    let mut s = String::new();
    let _ = f.read_to_string(&mut s);
    *offset += s.len() as u64;
    s
}

/// Print the project's container logs with a `service | ` prefix; with `follow`, until all of them have exited.
fn follow(p: &Project, only: Option<&str>, follow: bool) -> Res {
    let mut targets: Vec<(String, registry::Entry, u64)> = vec![];
    for (svc, s) in &p.file.services {
        if only.is_some_and(|o| o != svc) {
            continue;
        }
        if let Ok(e) = registry::find(&container_name(p, svc, s)) {
            targets.push((svc.clone(), e, 0));
        }
    }
    if let Some(o) = only
        && targets.is_empty()
    {
        return Err(format!("no container for service {o}").into());
    }
    let width = targets.iter().map(|t| t.0.len()).max().unwrap_or(0);
    loop {
        for (svc, e, off) in &mut targets {
            for line in read_new(&registry::log_path(&e.id), off).lines() {
                println!("{svc:<width$} | {line}");
            }
        }
        let alive = targets.iter().any(|(_, e, _)| registry::find(&e.id).is_ok_and(|x| x.running() || x.restarting));
        if !follow || !alive {
            if !follow {
                return Ok(());
            }
            for (svc, e, off) in &mut targets {
                for line in read_new(&registry::log_path(&e.id), off).lines() {
                    println!("{svc:<width$} | {line}");
                }
            }
            return Ok(());
        }
        thread::sleep(Duration::from_millis(200));
    }
}

/// Run one `docker compose` command (the implementation of every subcommand is in `compose_more.rs`).
pub fn run(args: &ComposeArgs) -> Res<i32> {
    let mut p = load(args)?;
    let words: Vec<String> = match &args.sub {
        ComposeSub::Raw(w) => w.clone(),
        ComposeSub::Up { detach, build } => ["up"].into_iter().chain(detach.then_some("-d")).chain(build.then_some("--build")).map(String::from).collect(),
        ComposeSub::Down { volumes } => ["down"].into_iter().chain(volumes.then_some("-v")).map(String::from).collect(),
        ComposeSub::Ps => vec!["ps".into()],
        ComposeSub::Logs { follow, service } => ["logs"].into_iter().chain(follow.then_some("-f")).map(String::from).chain(service.iter().cloned()).collect(),
        ComposeSub::Build => vec!["build".into()],
        ComposeSub::Config => vec!["config".into()],
    };
    more::run(&mut p, &words)
}

/// The `deploy:` section of a service, as far as single-node swarm uses it.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Deploy {
    pub replicas: Option<u32>,
    /// `restart_policy.condition`: any | on-failure | none.
    pub restart_condition: Option<String>,
    pub parallelism: Option<u32>,
    pub delay_s: Option<u64>,
    pub mem_mb: Option<u64>,
    pub cpu_percent: Option<u32>,
}

/// `deploy: {replicas, restart_policy, update_config, resources.limits}`.
pub fn deploy(v: &Value) -> Res<Deploy> {
    let mut d = Deploy {
        replicas: v.get("replicas").and_then(Value::as_u64).map(|n| n as u32),
        restart_condition: v.get("restart_policy").and_then(|r| r.get("condition")).and_then(scalar),
        ..Deploy::default()
    };
    if let Some(u) = v.get("update_config") {
        d.parallelism = u.get("parallelism").and_then(Value::as_u64).map(|n| n as u32);
        d.delay_s = u.get("delay").and_then(scalar).map(|s| parse_duration(&s).ok_or(format!("bad update_config.delay {s:?}"))).transpose()?;
    }
    if let Some(l) = v.get("resources").and_then(|r| r.get("limits")) {
        d.mem_mb = l.get("memory").map(mem_mb).transpose()?;
        // ponytail: `cpus` counts cores in Docker but cpu_percent is a share of the whole machine; cpus*100 clamped is a close-enough cap
        d.cpu_percent = l
            .get("cpus")
            .and_then(scalar)
            .map(|c| c.parse::<f64>().map(|f| (f * 100.0).round().clamp(1.0, 100.0) as u32).map_err(|_| format!("bad cpus {c:?}")))
            .transpose()?;
    }
    Ok(d)
}

/// One service of a stack file: its container settings and its `deploy:` section.
pub struct StackService {
    pub name: String,
    pub cfg: Config,
    pub deploy: Deploy,
}

/// Load a compose file for `docker stack deploy`. `build:` is not supported (swarm services need an image).
pub fn stack_services(file: &str, stack: &str) -> Res<Vec<StackService>> {
    let p = load(&ComposeArgs { file: Some(file.into()), project: Some(stack.into()), opts: Default::default(), sub: ComposeSub::Config })?;
    let mut out = vec![];
    for (name, s) in &p.file.services {
        let pl = plan(&p, name, s)?;
        if pl.build.is_some() {
            return Err(format!("service {name}: build is not supported by stack deploy; use an image").into());
        }
        let deploy = s.deploy.as_ref().map(deploy).transpose()?.unwrap_or_default();
        out.push(StackService { name: name.clone(), cfg: pl.cfg, deploy });
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn double_dollar_is_a_literal_dollar() {
        let out = interpolate("cmd: echo $$HOME ${SASTA_UNSET_VAR_X:-dflt}\n", Path::new("/nonexistent"), &[]);
        assert_eq!(out, "cmd: echo $HOME dflt");
    }

    #[test]
    fn env_file_forms_and_long_volume_syntax() {
        let y = |s: &str| serde_yaml::from_str::<Value>(s).unwrap();
        assert_eq!(env_files(&y("./a.env")), [("./a.env".to_string(), true)]);
        assert_eq!(env_files(&y("[a.env, {path: b.env, required: false}]")), [("a.env".to_string(), true), ("b.env".to_string(), false)]);
        assert_eq!(volume_str(&y("./x:/y:ro")).unwrap(), "./x:/y:ro");
        assert_eq!(volume_str(&y("{type: bind, source: ./x, target: /y, read_only: true}")).unwrap(), "./x:/y:ro");
        assert_eq!(volume_str(&y("{type: volume, source: data, target: /d}")).unwrap(), "data:/d");
        assert!(volume_str(&y("{type: tmpfs, target: /t}")).is_err());
    }

    #[test]
    fn yaml_merge_keys_apply() {
        let mut d: Value = serde_yaml::from_str("x: &d {image: redis, restart: always}\nservices:\n  a:\n    <<: *d\n    restart: no\n").unwrap();
        d.apply_merge().unwrap();
        let f: File = serde_yaml::from_value(d).unwrap();
        assert_eq!(f.services["a"].image.as_deref(), Some("redis"));
        assert_eq!(f.services["a"].restart.as_deref(), Some("no"));
    }

    #[test]
    fn deploy_section_maps_to_swarm_settings() {
        let y = "replicas: 3\nrestart_policy: {condition: on-failure}\nupdate_config: {parallelism: 2, delay: 10s}\nresources: {limits: {cpus: '0.5', memory: 128M}}";
        let d = deploy(&serde_yaml::from_str(y).unwrap()).unwrap();
        assert_eq!(
            d,
            Deploy { replicas: Some(3), restart_condition: Some("on-failure".into()), parallelism: Some(2), delay_s: Some(10), mem_mb: Some(128), cpu_percent: Some(50) }
        );
        assert_eq!(deploy(&serde_yaml::from_str("{}").unwrap()).unwrap(), Deploy::default());
        assert!(deploy(&serde_yaml::from_str("update_config: {delay: soon}").unwrap()).is_err());
    }

    fn project(yaml: &str) -> Project {
        Project { name: "demo".into(), dir: PathBuf::from("/proj"), file: serde_yaml::from_str(yaml).unwrap(), raw: Value::Null, profiles: vec![] }
    }

    fn one(yaml: &str, svc: &str) -> Plan {
        let p = project(yaml);
        plan(&p, svc, &p.file.services[svc]).unwrap()
    }

    #[test]
    fn maps_a_service_to_a_container_config() {
        let y = r#"
services:
  web:
    image: nginx
    command: ["nginx", "-g", "daemon off;"]
    environment: {A: "1", B: null}
    ports: ["8080:80", "127.0.0.1:9090:90", 7000]
    volumes: ["data:/var/lib/x", "./site:/site:ro", "/abs:/abs"]
    restart: unless-stopped
    mem_limit: 256m
    working_dir: /srv
    user: "1000"
    cap_drop: [ALL]
    security_opt: ["no-new-privileges:true", "apparmor:unconfined"]
    depends_on: {db: {condition: service_healthy}, cache: {condition: service_started}}
    healthcheck: {test: ["CMD", "curl", "-f", "x"], interval: 5s, retries: 2}
volumes: {data: {}}
"#;
        let p = one(y, "web");
        assert_eq!(p.container, "demo-web-1");
        let c = &p.cfg;
        assert_eq!((c.target.as_str(), c.cmd.as_slice(), c.detach), ("nginx", ["nginx", "-g", "daemon off;"].map(String::from).as_slice(), true));
        assert_eq!(c.network_name.as_deref(), Some("demo_default"));
        assert_eq!(c.aliases, ["web"]);
        assert_eq!(c.env, ["A=1", "B"]);
        // a bare container port ("7000") gets a free host port of its own
        assert_eq!(c.ports.iter().map(|p| (p.host, p.container)).take(2).collect::<Vec<_>>(), [(8080, 80), (9090, 90)]);
        assert!(c.ports.len() == 3 && c.ports[2].container == 7000 && c.ports[2].host != 0);
        assert_eq!(c.volumes[0], Volume::parse("demo_data:/var/lib/x").unwrap());
        assert_eq!(Path::new(&c.volumes[1].host), Path::new("/proj").join("site"));
        assert!(c.volumes[1].ro && c.volumes[2].host == "/abs");
        assert_eq!((c.restart, c.mem_bytes, c.workdir.as_deref(), c.user.as_deref()), (Restart::UnlessStopped, Some(256 << 20), Some("/srv"), Some("1000")));
        assert_eq!(c.cap_drop, ["ALL"]);
        assert!(docker_core::security::resolve(c).unwrap().no_new_privs);
        let h = c.health.as_ref().unwrap();
        assert_eq!((h.test.as_slice(), h.interval_s, h.retries), (["curl", "-f", "x"].map(String::from).as_slice(), 5, 2));
        let mut deps = p.deps.clone();
        deps.sort();
        assert_eq!(deps, [("cache".to_string(), false), ("db".to_string(), true)]);
    }

    #[test]
    fn build_entrypoint_and_shell_style_values() {
        let y = "services:\n  app:\n    build: {context: ./app, dockerfile: Df, target: dev, args: {V: \"2\"}}\n    entrypoint: [\"/bin/sh\", \"-c\"]\n    command: echo hi\n    healthcheck: {test: \"true\"}\n";
        let p = one(y, "app");
        let b = p.build.as_ref().unwrap();
        assert_eq!((b.tag.as_str(), b.args.as_slice()), ("demo-app", [("V".to_string(), "2".to_string())].as_slice()));
        assert!(b.context.ends_with("app") && b.file.as_ref().unwrap().ends_with("Df"));
        assert_eq!((p.cfg.target.as_str(), b.target.as_deref()), ("demo-app", Some("dev")));
        assert_eq!(p.cfg.entrypoint.as_deref(), Some("/bin/sh"));
        assert_eq!(p.cfg.cmd, ["-c", "echo", "hi"], "the rest of the entrypoint list leads the command");
        assert_eq!(p.cfg.health.as_ref().unwrap().test, ["/bin/sh", "-c", "true"]);
    }

    #[test]
    fn named_networks_and_errors() {
        let y = "services:\n  a:\n    image: x\n    networks: [back]\n  b:\n    image: x\n    ports: [\"53:53/udp\"]\n  c: {}\nnetworks: {back: {}}\n";
        let p = project(y);
        assert_eq!(plan(&p, "a", &p.file.services["a"]).unwrap().cfg.network_name.as_deref(), Some("demo_back"));
        assert!(plan(&p, "b", &p.file.services["b"]).unwrap().cfg.ports[0].udp, "udp ports are published as udp");
        assert!(plan(&p, "c", &p.file.services["c"]).is_err(), "no image and no build");
    }

    #[test]
    fn dependency_order_and_cycles() {
        let y = "services:\n  web: {image: x, depends_on: [api]}\n  api: {image: x, depends_on: [db]}\n  db: {image: x}\n";
        let pl = plans(&project(y)).unwrap();
        assert_eq!(order(&pl).unwrap(), ["db", "api", "web"]);
        let cyc = plans(&project("services:\n  a: {image: x, depends_on: [b]}\n  b: {image: x, depends_on: [a]}\n")).unwrap();
        assert!(order(&cyc).unwrap_err().to_string().contains("cycle"));
        let unknown = plans(&project("services:\n  a: {image: x, depends_on: [nope]}\n")).unwrap();
        assert!(order(&unknown).is_err());
    }

    #[test]
    fn interpolation_and_helpers() {
        let dir = std::env::temp_dir().join(format!("rd-compose-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        // unlikely names: a variable that is already set in the environment wins over .env (as in Docker)
        fs::write(dir.join(".env"), "RD_TEST_TAG=1.25\n# c\nRD_TEST_NAME=\"quoted\"\n").unwrap();
        let out = interpolate("image: nginx:${RD_TEST_TAG}\nn: ${RD_TEST_NAME}\nd: ${RD_TEST_MISSING:-dflt}\n# ${RD_TEST_TAG} stays in comments", &dir, &[]);
        assert_eq!(out, "image: nginx:1.25\nn: quoted\nd: dflt\n# ${RD_TEST_TAG} stays in comments");
        assert_eq!(sanitize("My App_2!"), "myapp_2");
        assert_eq!(mem_mb(&Value::String("512m".into())).unwrap(), 512);
        assert_eq!(mem_mb(&Value::String("1g".into())).unwrap(), 1024);
        assert_eq!(mem_mb(&serde_yaml::from_str("1048576").unwrap()).unwrap(), 1);
        let _ = fs::remove_dir_all(dir);
    }
}
