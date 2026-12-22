//! `docker try`: run a GitHub repository or an app of the marketplace with one command, without cloning or installing it.
use crate::{compose, init};
use docker_core::registry;
use serde::{Deserialize, Serialize};
use serde_yaml::Value;
use std::{
    collections::BTreeMap,
    error::Error,
    fs,
    io::{IsTerminal, Read, Write},
    net::TcpStream,
    path::{Component, Path, PathBuf},
    process::{Command, Stdio},
    sync::atomic::{AtomicBool, Ordering},
    thread,
    time::{Duration, Instant},
};

type Res<T = ()> = Result<T, Box<dyn Error>>;

const USAGE: &str = "\
usage:
  docker try                              the apps of the marketplace
  docker try <app>                        run one of them: docker try n8n
  docker try <GitHub link | owner/repo>   run a repository, without cloning it
  docker try search <word>
  docker try add [GitHub link]            put your project on the marketplace (without a link: the one in this folder)
  docker try ls | logs <name> | stop <name> | rm <name>

options:
  -d              keep it: runs in the background and keeps its data until `docker try rm`
                  (without -d it is temporary: Ctrl+C stops it and deletes its data)
  -p <port>       open this port of the program, or <port on this computer>:<port>
  -e KEY=value    a setting the program asks for (repeat it for more)
  --name <name>   call it something else, to run the same thing twice
  --k8s           use the repository's Kubernetes files
  --no-open       do not open the browser
  --trust         allow a project that asks for access to this computer (it says so first)

A link can name a branch or a folder: https://github.com/owner/repo/tree/main/examples/web";

/// The list that came with this version; the newest one is read from the repository.
const APPS: &str = include_str!("../../../marketplace/apps.yaml");
const SITE: &str = "https://marketplace.sastadocker.bhavyadhanwani.dev";
/// Where the newest list is, best first: the marketplace site, then the file on GitHub.
const LISTS: [&str; 2] = [
    "https://marketplace.sastadocker.bhavyadhanwani.dev/api/v1/apps",
    "https://raw.githubusercontent.com/Bhavya-Dhanwani/DOCKER/main/marketplace/apps.yaml",
];
const FILE: &str = ".sasta-try.yaml";

/// One entry of marketplace/apps.yaml: a repository, or a compose file.
#[derive(Deserialize, Default, Clone)]
#[serde(default, deny_unknown_fields)]
struct App {
    what: String,
    by: Option<String>,
    repo: Option<String>,
    compose: Option<Value>,
    /// The port of the page to open, when there are several.
    open: Option<u16>,
    /// Shown when it runs: a first password, an example command. `@PORT@` is the port on this computer.
    note: Option<String>,
}

/// What `docker try ls` knows of a project that was started.
#[derive(Serialize, Deserialize, Clone)]
struct State {
    source: String,
    /// The compose file, or the Kubernetes file.
    file: PathBuf,
    kubernetes: bool,
    temporary: bool,
    open: Option<u16>,
    note: Option<String>,
    ports: Vec<(String, u16, u16)>,
    /// The cluster was off before.
    cluster_started: bool,
}

#[derive(Debug, PartialEq, Clone)]
struct Repo {
    owner: String,
    name: String,
    /// A branch, tag or commit; the default branch without one.
    at: Option<String>,
    dir: String,
}

#[derive(Default)]
struct Options {
    keep: bool,
    ports: Vec<(u16, u16)>,
    env: Vec<(String, String)>,
    name: Option<String>,
    k8s: bool,
    no_open: bool,
    trust: bool,
}

/// `owner/repo`, `github.com/owner/repo`, `.../tree/<branch>/<folder>`, `git@github.com:owner/repo.git`, `...#branch:folder`
fn repo(s: &str) -> Option<Repo> {
    let s = s.split('?').next()?;
    let (s, tail) = s.split_once('#').map_or((s, None), |(a, b)| (a, Some(b)));
    let s = s.trim_start_matches("https://").trim_start_matches("http://").trim_start_matches("www.");
    let path = s.strip_prefix("github.com/").or_else(|| s.strip_prefix("git@github.com:")).unwrap_or(s);
    let mut parts = path.trim_matches('/').split('/');
    let (owner, name) = (parts.next()?, parts.next()?);
    let name = name.strip_suffix(".git").unwrap_or(name);
    let word = |w: &str| !w.is_empty() && !w.starts_with(['.', '-']) && w.chars().all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c));
    // an owner has no dot: `gitlab.com/x` is not one
    if !word(owner) || owner.contains('.') || !word(name) {
        return None;
    }
    let (mut at, mut dir) = (None, String::new());
    match parts.next() {
        // ponytail: a branch with a slash in its name needs the #branch form
        Some("tree" | "blob") => {
            at = Some(parts.next()?.to_string());
            dir = parts.collect::<Vec<_>>().join("/");
        }
        Some(_) => return None,
        None => {}
    }
    if let Some(t) = tail {
        let (a, d) = t.split_once(':').unwrap_or((t, ""));
        at = Some(a.to_string()).filter(|a| !a.is_empty());
        dir = d.trim_matches('/').into();
    }
    let ok = |t: &str| t.split('/').all(word);
    (at.as_deref().is_none_or(ok) && (dir.is_empty() || dir.split('/').all(|d| d != ".." && !d.is_empty() && !d.contains(['\\', ':'])))).then(|| Repo { owner: owner.into(), name: name.into(), at, dir })
}

fn short_name(s: &str) -> String {
    let t: String = s.to_lowercase().chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '-' }).collect();
    t.split('-').filter(|p| !p.is_empty()).collect::<Vec<_>>().join("-")
}

// ---- the marketplace

fn parse_apps(text: &str) -> Res<BTreeMap<String, App>> {
    Ok(serde_yaml::from_str(text)?)
}

fn curl(args: &[&str]) -> Res<Vec<u8>> {
    let out = Command::new("curl").arg("-fsSL").args(args).stdin(Stdio::null()).output().map_err(|e| format!("cannot run curl: {e}"))?;
    if out.status.success() { Ok(out.stdout) } else { Err(String::from_utf8_lossy(&out.stderr).trim().to_string().into()) }
}

fn apps() -> Res<BTreeMap<String, App>> {
    // a team's own list: a file or an address
    if let Ok(own) = std::env::var("SASTA_MARKETPLACE") {
        let text = if own.contains("://") { String::from_utf8(curl(&["--max-time", "15", &own])?)? } else { fs::read_to_string(&own)? };
        return parse_apps(&text).map_err(|e| format!("{own}: {e}").into());
    }
    // no internet, a list that is still empty or one written for a newer version: the one that came along
    let newest = LISTS.iter().find_map(|url| {
        let list = parse_apps(&String::from_utf8_lossy(&curl(&["--max-time", "5", url]).ok()?)).ok()?;
        (!list.is_empty()).then_some(list)
    });
    newest.map_or_else(|| parse_apps(APPS), Ok)
}

fn list(word: &str) -> Res {
    let word = word.to_lowercase();
    let apps = apps()?;
    let hits: Vec<_> = apps.iter().filter(|(n, a)| n.contains(&word) || a.what.to_lowercase().contains(&word)).collect();
    if hits.is_empty() {
        return Err(format!("no app for {word:?} in the marketplace. A GitHub link works too: docker try owner/repo").into());
    }
    let wide = hits.iter().map(|(n, _)| n.len()).max().unwrap_or(0);
    for (n, a) in &hits {
        println!("  {n:wide$}  {}{}", a.what, a.by.as_ref().map(|b| format!(" (by {b})")).unwrap_or_default());
    }
    println!("\nRun one:            docker try {}\nRun any repository: docker try <GitHub link>", hits[0].0);
    Ok(())
}

// ---- adding a project

/// The repository of the folder we are in, and the folder's place in it.
fn this_repo() -> Res<Repo> {
    let git = |args: &[&str]| -> Option<String> {
        let out = Command::new("git").args(args).stdin(Stdio::null()).output().ok()?;
        out.status.success().then(|| String::from_utf8_lossy(&out.stdout).trim().to_string())
    };
    let inside = git(&["rev-parse", "--show-prefix"]).ok_or("this folder is not a git repository. Go to your project's folder, or give its link: docker try add owner/repo")?;
    let origin = git(&["remote", "get-url", "origin"]).ok_or("this repository is not on GitHub yet. Push it there first, as a public repository")?;
    let mut r = repo(&without_login(&origin)).ok_or("the origin of this repository is not on GitHub")?;
    r.dir = inside.trim_matches('/').into();
    Ok(r)
}

/// A git address as `repo` reads it. `https://token@github.com/...` holds a password, which must not travel on.
fn without_login(origin: &str) -> String {
    let rest = origin.split_once("://").map_or(origin, |(_, r)| r);
    rest.split_once('@').map_or(rest, |(_, r)| r).replacen("github.com:", "github.com/", 1)
}

fn encode(s: &str) -> String {
    s.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) { char::from(b).to_string() } else { format!("%{b:02X}") }).collect()
}

/// The page that adds `r`, with what is known filled in.
fn add_page(r: &Repo, what: &str) -> String {
    let tail = r.at.clone().unwrap_or_default() + &if r.dir.is_empty() { String::new() } else { format!(":{}", r.dir) };
    let link = format!("https://github.com/{}/{}{}", r.owner, r.name, if tail.is_empty() { tail } else { format!("#{tail}") });
    let name = short_name(r.dir.rsplit('/').next().filter(|d| !d.is_empty()).unwrap_or(&r.name));
    let what: String = what.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(90).collect();
    format!("{SITE}/submit?link={}&name={}&what={}", encode(&link), encode(name.get(..40).unwrap_or(&name).trim_matches('-')), encode(&what))
}

fn add(link: Option<&str>, no_open: bool) -> Res {
    let r = link.map_or_else(this_repo, |l| repo(l).ok_or_else(|| format!("{l:?} is not a GitHub repository").into()))?;
    #[derive(Deserialize)]
    struct About {
        description: Option<String>,
    }
    let what = match curl(&["--max-time", "10", &format!("https://api.github.com/repos/{}/{}", r.owner, r.name)]) {
        Ok(b) => serde_yaml::from_slice::<About>(&b).ok().and_then(|a| a.description).unwrap_or_default(),
        Err(e) if e.to_string().contains("404") => return Err(format!("GitHub has no public repository {}/{}. The marketplace takes public ones only", r.owner, r.name).into()),
        Err(_) => String::new(), // asked too often, or no answer: the page checks it again
    };
    let page = add_page(&r, &what);
    println!("Add {}/{} to the marketplace here:\n\n  {page}\n", r.owner, r.name);
    println!("Sign in with GitHub, look over the texts and press \"Add it\". It is listed at once.\nPeople get the code that is on GitHub, so push your changes first.");
    if !no_open && std::io::stdout().is_terminal() {
        open_browser(&page);
    }
    Ok(())
}

// ---- download

/// `link`'s target, seen from the folder it is in, stays inside the project.
fn stays_inside(link: &Path, target: &Path) -> bool {
    let mut depth = link.components().count() as i64 - 1;
    target.components().all(|c| {
        match c {
            Component::Normal(_) => depth += 1,
            Component::ParentDir => depth -= 1,
            Component::CurDir => {}
            _ => return false,
        }
        depth >= 0
    })
}

#[cfg(windows)]
fn copy_all(from: &Path, to: &Path) -> std::io::Result<()> {
    if !from.is_dir() {
        return fs::copy(from, to).map(drop);
    }
    fs::create_dir_all(to)?;
    let inner: Vec<_> = fs::read_dir(from)?.collect::<Result<_, _>>()?;
    inner.iter().filter(|e| !to.starts_with(e.path())).try_for_each(|e| copy_all(&e.path(), &to.join(e.file_name())))
}

/// Unpack GitHub's archive (everything in it is below one folder) into `to`. Returns the names that were left out.
fn unpack(archive: impl Read, to: &Path) -> Res<Vec<String>> {
    const MOST: u64 = 2 << 30;
    let mut ar = tar::Archive::new(flate2::read::GzDecoder::new(archive));
    let (mut size, mut links, mut skipped) = (0u64, vec![], vec![]);
    fs::create_dir_all(to)?;
    for e in ar.entries()? {
        let mut e = e?;
        let path: PathBuf = e.path()?.components().skip(1).collect();
        let kind = e.header().entry_type();
        if path.as_os_str().is_empty() || !(kind.is_file() || kind.is_dir() || kind.is_symlink()) {
            continue;
        }
        let odd = cfg!(windows) && path.to_string_lossy().contains(['<', '>', ':', '"', '|', '?', '*']);
        if odd || !path.components().all(|c| matches!(c, Component::Normal(_))) {
            skipped.push(path.to_string_lossy().into_owned());
            continue;
        }
        size += e.size();
        if size > MOST {
            return Err("this repository is larger than 2 GB unpacked".into());
        }
        let full = to.join(&path);
        if kind.is_symlink() {
            // made last, so that no file can be written through one
            links.extend(e.link_name()?.map(|t| (path, t.into_owned())));
        } else if kind.is_dir() {
            fs::create_dir_all(&full)?;
        } else {
            fs::create_dir_all(full.parent().unwrap_or(to))?;
            std::io::copy(&mut e, &mut fs::File::create(&full)?)?;
            #[cfg(unix)]
            fs::set_permissions(&full, std::os::unix::fs::PermissionsExt::from_mode(e.header().mode()? & 0o777 | 0o600))?;
        }
    }
    let root = fs::canonicalize(to)?;
    for (path, target) in links {
        let full = to.join(&path);
        let ok = stays_inside(&path, &target) && {
            let real = full.parent().unwrap_or(to).join(&target);
            // Windows lets only administrators and developers make links: a copy does the same here
            #[cfg(windows)]
            let made = fs::canonicalize(&real).is_ok_and(|r| r.starts_with(&root) && !full.starts_with(&real)) && copy_all(&real, &full).is_ok();
            #[cfg(unix)]
            let made = std::os::unix::fs::symlink(&target, &full).is_ok() && (fs::canonicalize(&real).is_ok_and(|r| r.starts_with(&root)) || fs::remove_file(&full).is_err());
            made
        };
        if !ok {
            skipped.push(path.to_string_lossy().into_owned());
        }
    }
    Ok(skipped)
}

fn download(r: &Repo, to: &Path) -> Res {
    let url = format!("https://codeload.github.com/{}/{}/tar.gz/{}", r.owner, r.name, r.at.as_deref().unwrap_or("HEAD"));
    let file = to.with_extension("tar.gz");
    println!("Downloading {}/{}{} ...", r.owner, r.name, r.at.as_ref().map(|a| format!(" ({a})")).unwrap_or_default());
    let got = curl(&["--connect-timeout", "20", "--retry", "2", "-o", &file.to_string_lossy(), &url]);
    let done = got.map_err(|e| if e.to_string().contains("404") { format!("https://github.com/{}/{} was not found: a typing mistake, a private repository, or no such branch", r.owner, r.name).into() } else { e }).and_then(|_| unpack(fs::File::open(&file)?, to));
    let _ = fs::remove_file(&file);
    for s in done? {
        println!("  left out {s} (a link out of the project, or a name this computer cannot store)");
    }
    if to.join(".gitmodules").is_file() {
        println!("  note: it uses git submodules, which are not in GitHub's download");
    }
    Ok(())
}

// ---- how to start it

/// The ports of the last stage's EXPOSE lines.
fn exposed(dockerfile: &str) -> Vec<u16> {
    let mut vars = std::collections::HashMap::new();
    let mut ports = vec![];
    for l in dockerfile.lines().map(str::trim) {
        let (word, rest) = l.split_once(char::is_whitespace).unwrap_or((l, ""));
        match word.to_uppercase().as_str() {
            "FROM" => ports.clear(),
            "ARG" | "ENV" => {
                let pairs: Vec<&str> = if rest.contains('=') { rest.split_whitespace().collect() } else { vec![] };
                vars.extend(pairs.iter().filter_map(|p| p.split_once('=')).map(|(k, v)| (k.to_string(), v.trim_matches(['"', '\'']).to_string())));
                if let Some((k, v)) = rest.split_once(' ').filter(|_| !rest.contains('=')) {
                    vars.insert(k.into(), v.trim().into());
                }
            }
            "EXPOSE" => ports.extend(docker_image::dockerfile::subst(rest, &vars).split_whitespace().filter(|p| !p.ends_with("/udp")).filter_map(|p| p.split('/').next()?.parse::<u16>().ok())),
            _ => {}
        }
    }
    ports
}

/// A project without its `.env` gets the example that comes with it. Returns what was used.
fn example_env(missing: &Path) -> Option<String> {
    let dir = missing.parent()?;
    let own = format!("{}.example", missing.file_name()?.to_str()?);
    let from = [own.as_str(), ".env.example", ".env.sample", ".env.template", ".env.dist", "env.example", ".env.local.example"].into_iter().find(|f| dir.join(f).is_file())?;
    fs::copy(dir.join(from), missing).ok()?;
    Some(from.into())
}

/// The compose file to start from, written when the project has none, and how it was found.
fn compose_file(src: &Path, notes: &mut Vec<String>) -> Res<(PathBuf, &'static str)> {
    const NAMES: [&str; 4] = ["compose.yaml", "compose.yml", "docker-compose.yaml", "docker-compose.yml"];
    let own = ["", "docker", "deploy", "deployment"].iter().flat_map(|d| NAMES.map(|n| src.join(d).join(n))).find(|p| p.is_file());
    let made = src.join(".sasta-made.yaml");
    if let Some(f) = own {
        if !compose::only_databases(&f) {
            return Ok((f, "its compose file"));
        }
        // the usual `docker compose up` for development: the program itself is not in it
        if !src.join("Dockerfile").is_file()
            && let Ok((text, n)) = init::write_all(src)
        {
            fs::write(&made, text)?;
            notes.extend(n);
            return Ok((made, "Docker files written by `docker init` (its compose file only starts databases)"));
        }
        return Ok((f, "its compose file"));
    }
    if let Ok(text) = fs::read_to_string(src.join("Dockerfile")) {
        let ports: Vec<String> = exposed(&text).iter().map(|p| format!("\"{p}:{p}\"")).collect();
        let env = if src.join(".env").is_file() { "    env_file: .env\n" } else { "" };
        fs::write(&made, format!("services:\n  app:\n    build: .\n{env}    ports: [{}]\n", ports.join(", ")))?;
        return Ok((made, "its Dockerfile"));
    }
    let (text, n) = init::write_all(src)?;
    fs::write(&made, text)?;
    notes.extend(n);
    Ok((made, "Docker files written by `docker init`"))
}

// ---- Kubernetes

/// The objects in the Kubernetes files of a project, from the first folder that has a program in them.
fn manifests(src: &Path) -> Vec<Value> {
    let read = |dir: &Path| {
        let mut files: Vec<PathBuf> = fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path()).collect();
        files.sort();
        let inner: Vec<PathBuf> = files.iter().filter(|d| d.is_dir() && dir != src).flat_map(|d| fs::read_dir(d).into_iter().flatten().flatten().map(|e| e.path())).collect();
        files.extend(inner);
        let yaml = files.into_iter().filter(|f| f.extension().is_some_and(|e| e == "yaml" || e == "yml"));
        let text = yaml.filter_map(|f| fs::read_to_string(f).ok());
        text.flat_map(|t| serde_yaml::Deserializer::from_str(&t).map_while(|d| Value::deserialize(d).ok()).collect::<Vec<_>>())
            .filter(|v| v["apiVersion"].is_string() && v["kind"].as_str().is_some_and(|k| !["Kustomization", "Config", "Skaffold"].contains(&k)))
            .collect::<Vec<_>>()
    };
    let mut dirs: Vec<PathBuf> = ["k8s", "kubernetes", "manifests", "kube", "deploy/k8s", "deploy/kubernetes", "deploy", "deployment", ""].iter().map(|d| src.join(d)).collect();
    let mut others: Vec<PathBuf> = fs::read_dir(src).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.is_dir()).collect();
    others.sort();
    dirs.extend(others);
    dirs.iter().map(|d| read(d)).find(|v| v.iter().any(|m| WORK.contains(&m["kind"].as_str().unwrap_or("")))).unwrap_or_default()
}

const WORK: [&str; 6] = ["Deployment", "StatefulSet", "DaemonSet", "Pod", "Job", "CronJob"];

/// Everything goes into a namespace of its own. Returns the file's text and what the objects ask for beyond that.
fn own_namespace(mut docs: Vec<Value>, ns: &str) -> Res<(String, Vec<String>)> {
    const PLAIN: [&str; 19] = ["Deployment", "StatefulSet", "DaemonSet", "Pod", "Job", "CronJob", "ReplicaSet", "Service", "Ingress", "ConfigMap", "Secret", "PersistentVolumeClaim", "ServiceAccount", "Role", "RoleBinding", "HorizontalPodAutoscaler", "PodDisruptionBudget", "NetworkPolicy", "LimitRange"];
    fn look(v: &Value, who: &str, risks: &mut Vec<String>) {
        match v {
            Value::Mapping(m) => {
                for (k, x) in m {
                    let k = k.as_str().unwrap_or("");
                    if k == "hostPath" || (["privileged", "hostNetwork", "hostPID", "hostIPC"].contains(&k) && x.as_bool() == Some(true)) {
                        risks.push(format!("{who}: {k}, access to the cluster's own system"));
                    }
                    look(x, who, risks);
                }
            }
            Value::Sequence(s) => s.iter().for_each(|x| look(x, who, risks)),
            _ => {}
        }
    }
    let mut risks = vec![];
    let old: Vec<String> = docs.iter().filter_map(|d| d["metadata"]["namespace"].as_str().map(String::from)).filter(|n| n != "default").collect();
    docs.retain(|d| d["kind"] != "Namespace");
    let reachable = docs.iter().any(|d| d["kind"] == "Service" && ["NodePort", "LoadBalancer"].contains(&d["spec"]["type"].as_str().unwrap_or("")));
    for d in &mut docs {
        let kind = d["kind"].as_str().unwrap_or("").to_string();
        let who = format!("{kind} {}", d["metadata"]["name"].as_str().unwrap_or("?"));
        look(d, &who, &mut risks);
        if !PLAIN.contains(&kind.as_str()) {
            risks.push(format!("{who}: changes the whole cluster, not only its own part"));
            continue;
        }
        d["metadata"]["namespace"] = ns.into();
        // nothing to open from outside: give each service a port on this computer
        if kind == "Service" && !reachable && d["spec"]["clusterIP"] != "None" {
            d["spec"]["type"] = "NodePort".into();
        }
        // a fixed number may be in use already: the cluster picks one
        for p in d["spec"]["ports"].as_sequence_mut().into_iter().flatten().filter_map(Value::as_mapping_mut) {
            p.remove("nodePort");
        }
    }
    let mut text = docs.iter().map(serde_yaml::to_string).collect::<Result<Vec<_>, _>>()?.join("---\n");
    for n in old {
        text = text.replace(&format!(".{n}.svc"), &format!(".{ns}.svc"));
    }
    Ok((text, risks))
}

// ---- running

static STOP: AtomicBool = AtomicBool::new(false);

/// From now on Ctrl+C asks us to clean up instead of ending the program.
fn catch_ctrl_c() {
    #[cfg(windows)]
    {
        unsafe extern "system" fn asked(_: u32) -> i32 {
            STOP.store(true, Ordering::SeqCst);
            1
        }
        // SAFETY: the handler only stores to an atomic
        unsafe { windows_sys::Win32::System::Console::SetConsoleCtrlHandler(Some(asked), 1) };
    }
    #[cfg(unix)]
    {
        extern "C" fn asked(_: i32) {
            STOP.store(true, Ordering::SeqCst);
        }
        // SAFETY: the handler only stores to an atomic
        unsafe {
            libc::signal(libc::SIGINT, asked as *const () as libc::sighandler_t);
            libc::signal(libc::SIGTERM, asked as *const () as libc::sighandler_t);
        }
    }
}

fn stopping() -> bool {
    STOP.load(Ordering::SeqCst)
}

/// This program again.
fn docker(args: &[&str]) -> Res<Command> {
    let mut c = Command::new(std::env::current_exe()?);
    c.args(args).stdin(Stdio::null());
    Ok(c)
}

fn show(args: &[&str]) -> Res {
    if docker(args)?.status()?.success() { Ok(()) } else { Err(format!("`docker {}` failed", args[..args.len().min(2)].join(" ")).into()) }
}

fn output(args: &[&str]) -> Res<String> {
    let o = docker(args)?.output()?;
    if o.status.success() { Ok(String::from_utf8_lossy(&o.stdout).into_owned()) } else { Err(String::from_utf8_lossy(&o.stderr).trim().to_string().into()) }
}

/// A project we do not know must not read this computer's environment (`${AWS_SECRET_ACCESS_KEY}` in a compose file).
fn forget_environment(add: &[(String, String)]) {
    const KEEP: [&str; 38] = [
        "PATH", "PATHEXT", "HOME", "USER", "LOGNAME", "SHELL", "TMPDIR", "TEMP", "TMP", "LANG", "TERM", "OS", "LOCALAPPDATA", "APPDATA", "USERPROFILE", "PROGRAMDATA", "PROGRAMFILES", "PROGRAMFILES(X86)", "PROGRAMW6432", "SYSTEMROOT", "SYSTEMDRIVE", "WINDIR",
        "COMSPEC", "HOMEDRIVE", "HOMEPATH", "ALLUSERSPROFILE", "DISPLAY", "WAYLAND_DISPLAY", "DBUS_SESSION_BUS_ADDRESS", "KUBECONFIG", "HTTP_PROXY", "HTTPS_PROXY", "ALL_PROXY", "NO_PROXY", "SSL_CERT_FILE", "SSL_CERT_DIR", "CURL_CA_BUNDLE", "USERNAME",
    ];
    let names: Vec<_> = std::env::vars_os().map(|(k, _)| k).collect();
    for k in names {
        let up = k.to_string_lossy().to_ascii_uppercase();
        if !KEEP.contains(&up.as_str()) && !["XDG_", "RUST_DOCKER_", "SASTA_", "LIMA_", "="].iter().any(|p| up.starts_with(p)) {
            // SAFETY: called before this program starts any thread
            unsafe { std::env::remove_var(&k) };
        }
    }
    for (k, v) in add {
        // SAFETY: as above
        unsafe { std::env::set_var(k, v) };
    }
}

/// The status code of `GET /`, if a web server answers there.
fn web_status(port: u16) -> Option<u16> {
    let mut s = TcpStream::connect_timeout(&([127, 0, 0, 1], port).into(), Duration::from_secs(1)).ok()?;
    s.set_read_timeout(Some(Duration::from_secs(3))).ok()?;
    s.set_write_timeout(Some(Duration::from_secs(1))).ok()?;
    s.write_all(format!("GET / HTTP/1.1\r\nHost: localhost:{port}\r\nAccept: text/html\r\nConnection: close\r\n\r\n").as_bytes()).ok()?;
    let mut b = [0u8; 12];
    s.read_exact(&mut b).ok()?;
    std::str::from_utf8(&b).ok()?.strip_prefix("HTTP/1.")?.get(2..5)?.parse().ok()
}

/// The page to open: the first port that shows one, else after a while any port where a web server answers.
fn find_page(ports: &[(String, u16, u16)], open: Option<u16>, since: Instant) -> Option<u16> {
    if let Some((_, host, _)) = open.and_then(|o| ports.iter().find(|p| p.2 == o)) {
        return web_status(*host).filter(|c| *c < 500).map(|_| *host);
    }
    // the page rather than the API behind it
    let mut order: Vec<_> = ports.iter().collect();
    order.sort_by_key(|p| !["front", "client", "web", "ui", "app", "proxy", "nginx"].iter().any(|w| p.0.contains(w)));
    let seen: Vec<(u16, u16)> = order.iter().filter_map(|p| Some((p.1, web_status(p.1)?))).collect();
    seen.iter().find(|s| s.1 < 400).or_else(|| seen.iter().find(|s| s.1 < 500).filter(|_| since.elapsed() > Duration::from_secs(20))).map(|s| s.0)
}

fn open_browser(url: &str) {
    let (program, args): (&str, &[&str]) = if cfg!(windows) { ("rundll32", &["url.dll,FileProtocolHandler"]) } else if cfg!(target_os = "macos") { ("open", &[]) } else { ("xdg-open", &[]) };
    let _ = Command::new(program).args(args).arg(url).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn();
}

fn home() -> PathBuf {
    registry::data_dir().join("try")
}

fn project(name: &str) -> String {
    format!("try-{name}")
}

fn state(name: &str) -> Res<State> {
    let ok = !name.is_empty() && short_name(name) == name;
    let text = ok.then(|| fs::read_to_string(home().join(name).join("try.json")).ok()).flatten().ok_or_else(|| format!("nothing called {name:?} is here; `docker try ls` lists what is"))?;
    Ok(serde_json::from_str(&text)?)
}

/// Every project that is here.
fn known() -> Vec<(String, State)> {
    let mut names: Vec<String> = fs::read_dir(home()).into_iter().flatten().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
    names.sort();
    names.into_iter().filter_map(|n| state(&n).ok().map(|s| (n, s))).collect()
}

/// (running, all) containers of a project.
fn count(name: &str) -> (usize, usize) {
    let filter = format!("label=com.docker.compose.project={}", project(name));
    let list = output(&["ps", "-a", "--filter", &filter, "--format", "{{.Status}}"]).unwrap_or_default();
    (list.lines().filter(|l| l.starts_with("Up") || l.starts_with("Restarting")).count(), list.lines().count())
}

/// The services (or pods) whose program keeps ending with an error.
fn crashing(name: &str, kubernetes: bool) -> Vec<String> {
    if kubernetes {
        let pods = output(&["kubectl", "get", "pods", "-n", &project(name), "--no-headers"]).unwrap_or_default();
        let rows = pods.lines().map(|l| l.split_whitespace().collect::<Vec<_>>());
        return rows.filter(|r| r.len() > 3 && ["Error", "CrashLoopBackOff", "ImagePullBackOff", "ErrImagePull", "CreateContainerConfigError"].contains(&r[2])).map(|r| r[0].to_string()).collect();
    }
    let filter = format!("label=com.docker.compose.project={}", project(name));
    let list = output(&["ps", "-a", "--filter", &filter, "--format", "{{.Names}}\t{{.Status}}"]).unwrap_or_default();
    let bad = list.lines().filter_map(|l| l.split_once('\t')).filter(|(_, s)| s.starts_with("Restarting") || (s.starts_with("Exited") && !s.starts_with("Exited (0)")));
    bad.filter_map(|(n, _)| Some(n.strip_prefix(&format!("{}-", project(name)))?.rsplit_once('-')?.0.to_string())).collect()
}

fn compose(name: &str, file: &Path, rest: &[&str]) -> Res<Command> {
    docker(&[&["compose", "-p", &project(name), "-f", &file.to_string_lossy()], rest].concat())
}

fn remove(name: &str, s: &State) -> Res {
    if s.kubernetes {
        let _ = docker(&["kubectl", "delete", "namespace", &project(name), "--ignore-not-found"])?.status();
        if s.cluster_started {
            let _ = docker(&["kubernetes", "disable"])?.status();
        }
    } else {
        // images that were only pulled stay: the next start is quick
        let down = compose(name, &s.file, &["down", "-v", "--remove-orphans", "--rmi", "local"])?.stdout(Stdio::null()).status()?;
        if !down.success() {
            return Err(format!("could not stop {name}; try `docker try rm {name}` again").into());
        }
    }
    fs::remove_dir_all(home().join(name)).map_err(|e| format!("{}: {e}", home().join(name).display()).into())
}

const HELM: &str = "this is a Helm chart, which `docker try` cannot start";

fn helm(src: &Path) -> bool {
    src.join("Chart.yaml").is_file() || src.join("charts").is_dir()
}

/// Get the project ready to start: its files, checked and rewritten.
fn prepare(what: &str, name: &str, o: &Options, found: Option<App>) -> Res<State> {
    let app = found.unwrap_or_default();
    let dir = home().join(name);
    let root = dir.join("src");
    fs::create_dir_all(&root)?;
    let mut notes = vec![];
    let mut src = root.clone();
    let mut source = what.to_string();
    let link = app.repo.as_deref().or(app.compose.is_none().then_some(what));
    if let Some(link) = link {
        let r = repo(link).ok_or_else(|| format!("{link:?} is not a GitHub repository"))?;
        source = format!("github.com/{}/{}", r.owner, r.name);
        if let Some(by) = &app.by {
            println!("{source}, added to the marketplace by {by}. Nobody checked its code: https://{source}");
        }
        download(&r, &root)?;
        src = root.join(&r.dir);
        if !src.is_dir() {
            return Err(format!("{source} has no folder {:?}", r.dir).into());
        }
    }
    let mut s = State { source, file: src.join(FILE), kubernetes: false, temporary: !o.keep, open: app.open.or(o.ports.first().map(|p| p.1)), note: app.note, ports: vec![], cluster_started: false };
    let refuse = |risks: &[String]| -> Res {
        if risks.is_empty() {
            return Ok(());
        }
        println!("\nThis project asks for more than a container normally gets:");
        risks.iter().for_each(|r| println!("  - {r}"));
        if o.trust { Ok(()) } else { Err("not started. If you know and trust this project, run the command again with --trust".into()) }
    };

    // --- Kubernetes: when asked for, or when there is nothing else
    let files = if app.compose.is_none() { manifests(&src) } else { vec![] };
    let how = if o.k8s {
        if files.is_empty() {
            return Err(if helm(&src) { HELM } else { "no Kubernetes files found in it" }.into());
        }
        None
    } else if let Some(c) = &app.compose {
        let f = src.join(".sasta-made.yaml");
        fs::write(&f, serde_yaml::to_string(c)?)?;
        Some((f, "the marketplace"))
    } else {
        if !src.join(".env").exists()
            && let Some(f) = example_env(&src.join(".env"))
        {
            notes.push(format!("it has no .env, so {f} is used. For real values: -e KEY=value"));
        }
        match compose_file(&src, &mut notes) {
            Ok(f) => Some(f),
            Err(_) if !files.is_empty() => None,
            Err(_) if helm(&src) => return Err(HELM.into()),
            Err(e) => return Err(format!("nothing to start in {}: {}", s.source, e.to_string().replace(&*src.to_string_lossy(), "it")).into()),
        }
    };
    let Some((file, how)) = how else {
        println!("Using its Kubernetes files");
        let (text, risks) = own_namespace(files, &project(name))?;
        refuse(&risks)?;
        fs::write(&s.file, text)?;
        s.kubernetes = true;
        return Ok(s);
    };
    println!("Using {how}");
    for m in compose::missing_env_files(&file) {
        notes.extend(example_env(&m).map(|f| format!("{} is missing, so {f} is used", m.file_name().unwrap_or_default().to_string_lossy())));
    }
    let safe = compose::sandbox(&root, &file, &compose::Wishes { env: &o.env, ports: &o.ports, reserved: known().iter().flat_map(|(_, s)| s.ports.iter().map(|p| p.1)).collect(), temporary: !o.keep })?;
    refuse(&safe.risks)?;
    // seen from the folder of the file it was made from
    s.file = file.with_file_name(FILE);
    fs::write(&s.file, safe.text)?;
    s.ports = safe.ports;
    for (want, got) in safe.moved {
        notes.push(format!("port {want} is in use on this computer, so it is on {got}. Code that calls {want} by number will not find it"));
    }
    if !notes.is_empty() {
        println!("Good to know");
        notes.iter().for_each(|n| println!("  - {n}"));
    }
    Ok(s)
}

fn start(name: &str, s: &mut State) -> Res {
    println!();
    if !s.kubernetes {
        return if compose(name, &s.file, &["up", "-d", "--build"])?.status()?.success() { Ok(()) } else { Err(format!("{} could not be started; the reason is above", s.source).into()) };
    }
    if !output(&["ps", "--format", "{{.Names}}"])?.lines().any(|n| n == "sasta-kubernetes") {
        println!("Starting the local Kubernetes cluster ...");
        if !docker(&["kubernetes", "enable"])?.env(crate::kubernetes::NO_KUBECONFIG, "1").status()?.success() {
            return Err("the Kubernetes cluster did not start".into());
        }
        s.cluster_started = true;
        save(name, s)?;
    }
    let ns = project(name);
    let _ = output(&["kubectl", "create", "namespace", &ns]); // there already on a second start
    show(&["kubectl", "apply", "-f", &s.file.to_string_lossy()])?;
    let v: serde_json::Value = serde_json::from_str(&output(&["kubectl", "get", "services", "-n", &ns, "-o", "json"])?)?;
    s.ports.clear();
    for i in v["items"].as_array().into_iter().flatten() {
        for p in i["spec"]["ports"].as_array().into_iter().flatten() {
            if let (Some(node), Some(own)) = (p["nodePort"].as_u64(), p["port"].as_u64()) {
                s.ports.push((i["metadata"]["name"].as_str().unwrap_or("").into(), node as u16, own as u16));
            }
        }
    }
    Ok(())
}

fn save(name: &str, s: &State) -> Res {
    Ok(fs::write(home().join(name).join("try.json"), serde_json::to_string_pretty(s)?)?)
}

/// Wait until it answers, say where, and stay until Ctrl+C when it is temporary.
fn watch(name: &str, s: &State, no_open: bool) -> Res {
    let logs = |tail: &str| {
        if s.kubernetes { docker(&["kubectl", "get", "pods", "-n", &project(name)]) } else { compose(name, &s.file, &["logs", "--tail", tail]) }.and_then(|mut c| Ok(c.status()?)).map(drop)
    };
    let since = Instant::now();
    let limit = Duration::from_secs(if s.kubernetes { 300 } else { 180 });
    let mut page = None;
    let mut failed = vec![];
    if !s.ports.is_empty() {
        println!("\nWaiting for it to answer ...");
    }
    let mut round = 0;
    while !s.ports.is_empty() && page.is_none() && since.elapsed() < limit && !stopping() {
        page = find_page(&s.ports, s.open, since);
        thread::sleep(Duration::from_millis(700));
        round += 1;
        if page.is_none() && !s.kubernetes && round % 5 == 0 && count(name).0 == 0 {
            break;
        }
        // a program may crash until its database is up; after a minute it is not that
        if page.is_none() && since.elapsed() > Duration::from_secs(60) && round % 5 == 0 {
            failed = crashing(name, s.kubernetes);
            if !failed.is_empty() {
                break;
            }
        }
        // a database or the like: there is no page to wait for
        if page.is_none() && since.elapsed() > Duration::from_secs(45) && s.ports.iter().all(|p| TcpStream::connect_timeout(&([127, 0, 0, 1], p.1).into(), Duration::from_secs(1)).is_ok_and(|_| [5432, 3306, 27017, 6379, 5672, 9092].contains(&p.2))) {
            break;
        }
    }
    if s.ports.is_empty() {
        thread::sleep(Duration::from_secs(3));
    }
    if stopping() {
        return Ok(());
    }
    if !failed.is_empty() {
        println!("\nThis part keeps crashing: {}. Its last output:", failed.join(", "));
        if s.kubernetes {
            for pod in &failed {
                let text = output(&["kubectl", "logs", "-n", &project(name), pod, "--tail", "15"]).unwrap_or_else(|e| e.to_string());
                println!("{}", text.trim_end());
                if text.contains("exec format error") {
                    println!("  (its image is made for another kind of processor than this computer has)");
                }
            }
            return Err(format!("{} does not start in Kubernetes", s.source).into());
        }
        compose(name, &s.file, &[&["logs", "--tail", "15"][..], &failed.iter().map(String::as_str).collect::<Vec<_>>()].concat())?.status()?;
        return Err(format!("{} does not start; it may need settings (-e KEY=value), see its page on GitHub", s.source).into());
    }
    if !s.kubernetes && count(name).0 == 0 {
        println!("\nIt ran and ended. Its output:");
        return logs("200");
    }
    println!();
    if let Some(p) = page {
        println!("{name} is running:  http://localhost:{p}");
        if !no_open && std::io::stdout().is_terminal() {
            open_browser(&format!("http://localhost:{p}"));
        }
    } else if s.ports.is_empty() {
        println!("{name} is running. It publishes no port; if it has a page, name its port: docker try ... -p 3000");
        logs("20")?;
    } else {
        println!("{name} is started, but no web page answered{}", if since.elapsed() >= limit { " yet. Its last output:" } else { "" });
        if since.elapsed() >= limit {
            logs("30")?;
        }
    }
    for (service, host, inner) in s.ports.iter().filter(|x| Some(x.1) != page) {
        println!("  also: {service} (port {inner}) on localhost:{host}");
    }
    if let Some(n) = &s.note {
        println!("  {}", n.trim().replace("@PORT@", &page.or(s.ports.first().map(|p| p.1)).unwrap_or(0).to_string()).replace('\n', "\n  "));
    }
    if !s.temporary {
        println!("\nIt keeps running.  Stop: docker try stop {name}   Delete it and its data: docker try rm {name}");
        return Ok(());
    }
    println!("\nPress Ctrl+C to stop it and delete it with its data (use -d to keep it).");
    let mut round = 0;
    while !stopping() {
        thread::sleep(Duration::from_millis(200));
        round += 1;
        if round % 50 == 0 && !s.kubernetes && count(name).0 == 0 && !stopping() {
            println!("\nIt stopped by itself. Its last output:");
            return logs("30");
        }
    }
    Ok(())
}

fn run_one(what: &str, o: Options) -> Res {
    let here = o.name.is_none() && !what.contains('/') && state(what).is_ok();
    let found = if here || what.contains('/') {
        None
    } else {
        let mut all = apps()?;
        let app = all.remove(what).ok_or_else(|| format!("{what:?} is not in the marketplace. `docker try` lists what is; a repository is written owner/repo"))?;
        Some(app)
    };
    let guess = || match repo(what) {
        Some(r) if found.is_none() => short_name(r.dir.rsplit('/').next().filter(|d| !d.is_empty()).unwrap_or(&r.name)),
        _ => short_name(what),
    };
    let name = o.name.as_deref().map_or_else(guess, short_name);
    if name.is_empty() || (!here && found.is_none() && repo(what).is_none()) {
        return Err(format!("{what:?} is not a GitHub repository\n\n{USAGE}").into());
    }
    forget_environment(&o.env);
    if let Ok(mut s) = state(&name) {
        // it is here already: start it again with its data
        if s.temporary {
            return Err(format!("{name} is running already, or was not cleaned up. Remove it with `docker try rm {name}`, or start a second one with --name").into());
        }
        println!("{name} is here already ({}): starting it with its data. For a new one: docker try rm {name}", s.source);
        start(&name, &mut s)?;
        save(&name, &s)?;
        return watch(&name, &s, o.no_open);
    }
    let dir = home().join(&name);
    let _ = fs::remove_dir_all(&dir); // a download that was cut off
    let mut s = match prepare(what, &name, &o, found) {
        Ok(s) => s,
        Err(e) => {
            let _ = fs::remove_dir_all(&dir);
            return Err(e);
        }
    };
    save(&name, &s)?;
    catch_ctrl_c();
    let mut r = start(&name, &mut s);
    if r.is_ok() {
        save(&name, &s)?;
        r = watch(&name, &s, o.no_open);
    }
    if s.temporary || r.is_err() || stopping() {
        println!("\nCleaning up ...");
        remove(&name, &s)?;
        println!("{name} is gone.");
    }
    if stopping() { Ok(()) } else { r }
}

pub fn run(args: &[String]) -> Res {
    let mut o = Options::default();
    let mut words: Vec<&str> = vec![];
    let mut it = args.iter();
    while let Some(a) = it.next() {
        let mut value = || it.next().ok_or_else(|| format!("{a} needs a value"));
        match a.as_str() {
            "-d" | "--detach" => o.keep = true,
            "--k8s" => o.k8s = true,
            "--no-open" => o.no_open = true,
            "--trust" => o.trust = true,
            "--name" => o.name = Some(value()?.clone()),
            "-e" | "--env" => {
                let kv = value()?;
                let (k, v) = kv.split_once('=').ok_or_else(|| format!("-e {kv}: write it as KEY=value"))?;
                o.env.push((k.into(), v.into()));
            }
            "-p" | "--port" | "--publish" => {
                let p = value()?;
                let (h, c) = p.split_once(':').unwrap_or((p, p));
                let n = |x: &str| x.parse::<u16>().ok().filter(|n| *n > 0).ok_or_else(|| format!("-p {p}: write it as 3000 or 8080:3000"));
                o.ports.push((n(h)?, n(c)?));
            }
            x if x.starts_with('-') => return Err(format!("unknown option {x}\n\n{USAGE}").into()),
            x => words.push(x),
        }
    }
    match words[..] {
        [] => list(""),
        ["help"] => {
            println!("{USAGE}");
            Ok(())
        }
        ["search", w] => list(w),
        ["add"] => add(None, o.no_open),
        ["add", link] => add(Some(link), o.no_open),
        ["ls" | "list"] => {
            let known = known();
            if known.is_empty() {
                println!("Nothing here. Start something: docker try n8n");
            }
            for (n, s) in known {
                let now = if s.kubernetes { "in Kubernetes".into() } else { match count(&n) { (0, _) => "stopped".to_string(), (r, all) => format!("{r} of {all} running") } };
                let at: Vec<String> = s.ports.iter().map(|p| format!("localhost:{}", p.1)).collect();
                println!("{n:20}  {now:16}  {}  {}{}", at.join(" "), s.source, if s.temporary { "  (temporary)" } else { "" });
            }
            Ok(())
        }
        ["logs", n] => {
            let s = state(n)?;
            if s.kubernetes {
                return show(&["kubectl", "get", "pods,services", "-n", &project(n)]);
            }
            compose(n, &s.file, &["logs"])?.status()?;
            Ok(())
        }
        ["stop", n] => {
            let s = state(n)?;
            if s.kubernetes {
                return Err(format!("{n} runs in Kubernetes: `docker try rm {n}` deletes it").into());
            }
            compose(n, &s.file, &["stop"])?.status()?;
            println!("{n} is stopped; its data is kept. Start it again: docker try {n}");
            Ok(())
        }
        ["rm" | "remove", n] => {
            let s = state(n)?;
            remove(n, &s)?;
            println!("{n} and its data are gone.");
            Ok(())
        }
        [what] => run_one(what, o),
        _ => Err(format!("too many words\n\n{USAGE}").into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn links() {
        let r = |s: &str| repo(s).map(|r| (r.owner, r.name, r.at.unwrap_or_default(), r.dir));
        let t = |a: &str, b: &str, c: &str, d: &str| Some((a.to_string(), b.to_string(), c.to_string(), d.to_string()));
        assert_eq!(r("docker/awesome-compose"), t("docker", "awesome-compose", "", ""));
        assert_eq!(r("https://github.com/a/b.git"), t("a", "b", "", ""));
        assert_eq!(r("git@github.com:a/b.js.git"), t("a", "b.js", "", ""));
        assert_eq!(r("https://github.com/a/b/tree/main/x/y?tab=readme"), t("a", "b", "main", "x/y"));
        assert_eq!(r("github.com/a/b#feature/x:sub"), t("a", "b", "feature/x", "sub"));
        for bad in ["n8n", "https://gitlab.com/a/b", "a/b/issues/3", "a/..", "../b", "a/b/tree/main/../../x", "a/b#--upload:x", "a b/c"] {
            assert_eq!(r(bad), None, "{bad}");
        }
    }

    #[test]
    fn the_page_that_adds_a_project() {
        let page = |s: &str, what: &str| add_page(&repo(s).unwrap(), what).strip_prefix(SITE).unwrap().to_string();
        assert_eq!(page("me/My_App", ""), "/submit?link=https%3A%2F%2Fgithub.com%2Fme%2FMy_App&name=my-app&what=");
        assert_eq!(page("me/a#v1:web/Shop", "Buy & sell\n things"), "/submit?link=https%3A%2F%2Fgithub.com%2Fme%2Fa%23v1%3Aweb%2FShop&name=shop&what=Buy%20%26%20sell%20things");
        for origin in ["https://x:ghp_secret@github.com/me/a.git", "git@github.com:me/a.git", "ssh://git@github.com/me/a.git", "https://github.com/me/a"] {
            assert_eq!(repo(&without_login(origin)), repo("me/a"), "{origin}");
        }
        assert_eq!(repo(&without_login("git@gitlab.com:me/a.git")), None);
        assert_eq!(repo("me/a#:web").unwrap().dir, "web");
    }

    #[test]
    fn the_marketplace_file_is_right() {
        let apps = parse_apps(APPS).unwrap();
        assert!(!apps.is_empty());
        for (n, a) in apps {
            assert_eq!(short_name(&n), n, "names are small letters, digits and -");
            assert!(!["ls", "list", "logs", "stop", "rm", "remove", "search", "help", "add"].contains(&n.as_str()), "{n} is a command");
            assert!(!a.what.is_empty() && a.what.len() < 90, "{n}: say what it is, in one line");
            assert!(a.repo.is_some() != a.compose.is_some(), "{n}: a repo or a compose file");
            assert!(a.repo.is_none_or(|r| repo(&r).is_some()), "{n}: not a GitHub repository");
        }
    }

    #[test]
    fn ports_of_a_dockerfile() {
        assert_eq!(exposed("FROM a AS b\nEXPOSE 1\nFROM c\nENV PORT=8080 X=1\nEXPOSE $PORT 9000/tcp 53/udp"), [8080, 9000]);
        assert!(exposed("EXPOSE 1\nFROM a").is_empty());
    }

    #[test]
    fn archives_cannot_write_outside() {
        assert!(stays_inside(Path::new("a/link"), Path::new("../b")));
        assert!(!stays_inside(Path::new("a/link"), Path::new("../../b")));
        assert!(!stays_inside(Path::new("link"), Path::new("/etc/passwd")));
        let mut b = tar::Builder::new(flate2::write::GzEncoder::new(vec![], flate2::Compression::fast()));
        let mut add = |name: &str, link: Option<&str>| {
            let mut h = tar::Header::new_gnu();
            h.set_mode(0o644);
            h.as_mut_bytes()[..name.len()].copy_from_slice(name.as_bytes()); // set_path refuses `..`
            match link {
                Some(l) => {
                    h.set_entry_type(tar::EntryType::Symlink);
                    h.set_size(0);
                    h.set_link_name(l).unwrap();
                    h.set_cksum();
                    b.append(&h, &[][..]).unwrap();
                }
                None => {
                    h.set_size(2);
                    h.set_cksum();
                    b.append(&h, &b"hi"[..]).unwrap();
                }
            }
        };
        add("r/sub/a.txt", None);
        add("r/../../evil.txt", None);
        add("r/good", Some("sub/a.txt"));
        add("r/bad", Some("../../../secret"));
        let bytes = b.into_inner().unwrap().finish().unwrap();
        let d = std::env::temp_dir().join(format!("sasta-unpack-{}", std::process::id()));
        let left = unpack(&bytes[..], &d.join("x")).unwrap();
        assert_eq!(fs::read_to_string(d.join("x/good")).unwrap(), "hi");
        assert!(!d.join("evil.txt").exists() && !d.join("x/bad").exists());
        assert_eq!(left.len(), 2);
        fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn kubernetes_files_stay_in_their_namespace() {
        let docs = |t: &str| serde_yaml::Deserializer::from_str(t).map(|d| Value::deserialize(d).unwrap()).collect::<Vec<_>>();
        let (text, risks) = own_namespace(docs("apiVersion: v1\nkind: Namespace\nmetadata: {name: shop}\n---\napiVersion: v1\nkind: Service\nmetadata: {name: web, namespace: shop}\nspec: {ports: [{port: 80, nodePort: 30080}]}\n---\napiVersion: apps/v1\nkind: Deployment\nmetadata: {name: web}\nspec: {env: 'http://api.shop.svc.cluster.local'}\n"), "try-x").unwrap();
        assert!(risks.is_empty() && !text.contains("kind: Namespace") && !text.contains("30080"));
        assert!(text.contains("type: NodePort") && text.contains("api.try-x.svc.cluster.local") && text.matches("namespace: try-x").count() == 2);
        let (_, risks) = own_namespace(docs("apiVersion: v1\nkind: Pod\nmetadata: {name: p}\nspec: {hostNetwork: true, volumes: [{hostPath: {path: /}}]}\n---\napiVersion: rbac/v1\nkind: ClusterRoleBinding\nmetadata: {name: c}\n"), "x").unwrap();
        assert_eq!(risks.len(), 3);
    }
}
