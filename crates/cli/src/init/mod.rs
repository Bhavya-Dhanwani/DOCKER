//! `docker init`: read a project and write its Dockerfile(s), compose.yaml and .dockerignore.
mod more;
mod onebox;
mod project;
mod stacks;
mod versions;

use docker_core::cli::INIT_USAGE;
use project::{link, slashes, Db, Link, PASSWORD};
use stacks::{Ctx, Service};
use std::{
    collections::BTreeMap,
    error::Error,
    fs,
    path::{Path, PathBuf},
};
use versions::Versions;

type Res<T = ()> = Result<T, Box<dyn Error>>;

#[derive(Clone, Copy, PartialEq, Debug)]
enum Kind {
    Php,
    Python,
    Go,
    Rust,
    Java,
    Scala,
    Deno,
    Elixir,
    Dart,
    Swift,
    C,
    Dotnet,
    Ruby,
    Node,
    Html,
}

/// What a folder's files say it is.
fn kind(dir: &Path) -> Option<Kind> {
    let has = |f: &str| dir.join(f).is_file();
    let ext = |e: &str| fs::read_dir(dir).into_iter().flatten().flatten().any(|f| f.path().extension().is_some_and(|x| x == e));
    Some(if has("composer.json") || has("artisan") || has("index.php") || has("public/index.php") || has("wp-load.php") {
        Kind::Php
    } else if has("manage.py") || has("requirements.txt") || has("pyproject.toml") || has("Pipfile") {
        Kind::Python
    } else if has("go.mod") {
        Kind::Go
    } else if has("Cargo.toml") && (more::is_rust_program(dir) || project::read(&dir.join("Cargo.toml"))?.contains("[workspace]")) {
        Kind::Rust
    } else if more::is_java_build(dir) {
        Kind::Java
    } else if ext("csproj") || ext("fsproj") {
        Kind::Dotnet
    } else if has("Gemfile") {
        Kind::Ruby
    } else if has("build.sbt") {
        Kind::Scala
    } else if has("mix.exs") {
        Kind::Elixir
    } else if has("pubspec.yaml") {
        Kind::Dart
    } else if has("Package.swift") {
        Kind::Swift
    } else if has("deno.json") || has("deno.jsonc") {
        Kind::Deno
    } else if has("package.json") {
        Kind::Node
    } else {
        return None;
    })
}

/// The folders that hold a program.
fn candidates(root: &Path) -> Vec<(PathBuf, Kind)> {
    let mut found: Vec<(PathBuf, Kind)> = vec![];
    let folders = project::folders(root);
    for dir in &folders {
        let Some(k) = kind(dir) else { continue };
        // part of a program further up: a WordPress plugin, a Maven module, a script's own requirements.txt
        let inside = found.iter().any(|(d, up)| dir.starts_with(d) && *up != Kind::Node && (*up == k || (k == Kind::Node && *up != Kind::Dotnet && dir.parent() != Some(d.as_path()))));
        if !inside {
            found.push((dir.clone(), k));
        }
    }
    // pages without any tooling, next to the other parts
    for dir in folders.iter().filter(|d| *d == root || d.parent() == Some(root)) {
        if dir.join("index.html").is_file() && !found.iter().any(|(d, _)| dir.starts_with(d) || (dir == root && d.starts_with(root))) {
            found.push((dir.clone(), Kind::Html));
        }
    }
    if found.is_empty() {
        // no build tool: the files themselves
        let src = project::sources(root, &[]);
        let k = if src.iter().any(|f| f.path.ends_with(".py") && !f.path.contains('/')) {
            Some(Kind::Python)
        } else if src.iter().any(|f| f.path.ends_with(".java")) {
            Some(Kind::Java)
        } else {
            more::is_c(&src).then_some(Kind::C)
        };
        found.extend(k.map(|k| (root.into(), k)));
    }
    found
}

fn detect(root: &Path, versions: &mut Versions) -> Vec<Service> {
    let found = candidates(root);
    let others: Vec<PathBuf> = found.iter().map(|(d, _)| d.clone()).collect();
    let mut cx = Ctx { root, others: &others, versions };
    found
        .iter()
        .flat_map(|(dir, k)| match k {
            Kind::Node => stacks::node(&mut cx, dir).into_iter().collect(),
            Kind::Dotnet => stacks::dotnet(&mut cx, dir).into_iter().collect(),
            Kind::Php => vec![stacks::php(&mut cx, dir)],
            Kind::Python => vec![stacks::python(&mut cx, dir)],
            Kind::Go => vec![stacks::go(&mut cx, dir)],
            Kind::Ruby => vec![stacks::ruby(&mut cx, dir)],
            Kind::Html => vec![stacks::site(&mut cx, dir)],
            Kind::Rust => more::rust(&mut cx, dir),
            Kind::Java => more::java(&mut cx, dir),
            Kind::Scala => more::scala(&mut cx, dir),
            Kind::Deno => more::deno(&mut cx, dir),
            Kind::Elixir => more::elixir(&mut cx, dir),
            Kind::Dart => more::dart(&mut cx, dir),
            Kind::Swift => more::swift(&mut cx, dir),
            Kind::C => more::c(&mut cx, dir),
        })
        .collect()
}

/// A compose service name from a folder name, not used yet.
fn service_name(dir: &Path, root: &Path, taken: &[String]) -> String {
    let raw = if dir == root { "app".into() } else { dir.file_name().unwrap_or_default().to_string_lossy().to_lowercase() };
    let clean: String = raw.chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '-' }).collect();
    let clean = clean.trim_matches('-');
    let base = if clean.is_empty() { "app" } else { clean };
    // the databases have these names
    let base = if ["mongo", "postgres", "mysql", "redis"].contains(&base) { format!("{base}-app") } else { base.to_string() };
    (1..).map(|i| if i == 1 { base.clone() } else { format!("{base}-{i}") }).find(|n| !taken.contains(n)).unwrap_or(base)
}

/// A YAML string (JSON's quoting is valid YAML).
fn q(s: &str) -> String {
    serde_json::Value::from(s).to_string()
}

/// A single database dump in the usual places: a new database starts with it.
fn dump(root: &Path) -> Option<PathBuf> {
    let mut all: Vec<PathBuf> = ["", "db", "database", "sql"].iter().flat_map(|d| fs::read_dir(root.join(d)).into_iter().flatten().flatten()).map(|e| e.path()).filter(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("sql"))).collect();
    all.sort();
    all.dedup();
    (all.len() == 1).then(|| all.remove(0))
}

/// Everything to write, as (path below the project's folder, text).
struct Plan {
    files: Vec<(String, String)>,
    /// (name, what, address)
    parts: Vec<(String, String, String)>,
    notes: Vec<String>,
}

fn plan(root: &Path, versions: &mut Versions, separate: bool) -> Res<Plan> {
    let mut services = detect(root, versions);
    if !separate {
        onebox::combine(root, &mut services);
    }
    if services.is_empty() {
        return Err(format!("no program found in {}. `docker init` knows Node.js, Deno, PHP, Python, Go, Rust, Java, Kotlin, Scala, .NET, Ruby, Elixir, Dart, Swift, C, C++ and plain HTML. A library, a phone app or another language has nothing it can start", root.display()).into());
    }
    let project = root.file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or("app".into());
    let mut names: Vec<String> = vec![];
    for s in &services {
        names.push(service_name(if s.combined { root } else { &s.dir }, root, &names));
    }
    // two programs cannot share a port on this computer
    let mut seen: Vec<u16> = vec![];
    for sites in [false, true] {
        // servers keep theirs first: the browser code calls them by it
        for s in services.iter_mut().filter(|s| s.port.is_some() && s.is_static == sites) {
            while seen.contains(&s.host_port) {
                s.host_port += 1;
            }
            seen.push(s.host_port);
        }
    }

    let mut notes: Vec<String> = vec![];
    // --- databases: the name the project uses, for every program the same
    let mut dbs: BTreeMap<Db, String> = BTreeMap::new();
    let default = |db: Db, dbs: &BTreeMap<Db, String>| dbs.get(&db).cloned().unwrap_or(project.clone());
    for s in &services {
        for &db in &s.dbs {
            if let Link::Local(_, name) = link(db, &s.env, "") {
                let known = dbs.entry(db).or_default();
                if known.is_empty() {
                    *known = name;
                }
            }
        }
    }
    dbs.values_mut().filter(|n| n.is_empty()).for_each(|n| *n = project.chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '_' }).collect());
    let mut wanted: Vec<Vec<Db>> = vec![];
    for (s, name) in services.iter_mut().zip(&names) {
        let mut mine = vec![];
        for db in std::mem::take(&mut s.dbs) {
            match link(db, &s.env, &default(db, &dbs)) {
                Link::Remote(host) => notes.push(format!("{name}: uses the {} server at {host} from its settings, so compose does not start one", db.service())),
                Link::Local(set, _) => {
                    if set.is_empty() && !s.set.iter().any(|(_, v)| v.contains(db.service())) {
                        notes.push(format!("{name}: no environment variable for the {} address was found. Inside compose it is {}:{}", db.service(), db.service(), db.port()));
                    }
                    s.set.extend(set);
                    mine.push(db);
                }
            }
        }
        // .env is written for development on this computer
        if s.env.values.contains_key("NODE_ENV") {
            s.set.push(("NODE_ENV".into(), "production".into()));
        }
        if s.env.values.get("HOST").is_some_and(|h| h == "localhost" || h == "127.0.0.1") {
            s.set.push(("HOST".into(), "0.0.0.0".into()));
        }
        wanted.push(mine);
        notes.extend(s.notes.iter().map(|n| format!("{name}: {}", n.replace("@SERVICE@", name))));
    }
    dbs.retain(|d, _| wanted.iter().flatten().any(|w| w == d));

    // --- compose.yaml
    let backend = services.iter().zip(&names).find(|(s, _)| !s.is_static && s.port.is_some()).map(|(s, n)| (n.clone(), s.port.unwrap_or(80)));
    // the top folder can hold one Dockerfile
    let shared_top = services.iter().any(|s| !s.combined && s.dir == root);
    let mut files = vec![];
    let mut parts = vec![];
    let mut y = String::from("# Made by `docker init`. Start everything: docker compose up --build -d\nservices:\n");
    for ((s, name), mine) in services.iter_mut().zip(&names).zip(&wanted) {
        let rel = slashes(s.dir.strip_prefix(root).unwrap_or(&s.dir));
        let here = if rel.is_empty() { ".".to_string() } else { format!("./{rel}") };
        let top = rel.is_empty() || (s.combined && !shared_top);
        let file = if top { "Dockerfile".to_string() } else { format!("{rel}/Dockerfile") };
        y += &format!("  {name}:\n    build:\n      context: {}\n", q(if s.whole_project { "." } else { &here }));
        if s.whole_project && !top {
            y += &format!("      dockerfile: {}\n", q(&file));
        }
        if !s.build_args.is_empty() {
            y += "      args: # built into the files the browser gets, so never put a secret here\n";
            for (k, v) in &s.build_args {
                let v = if v.contains(['}', '$']) { v.replace('$', "$$") } else { format!("${{{k}:-{v}}}") };
                y += &format!("        {k}: {}\n", q(&v));
            }
        }
        if let Some(p) = s.port {
            y += &format!("    ports:\n      - \"{}:{p}\"\n", s.host_port);
            parts.push((name.clone(), s.what.clone(), format!("http://localhost:{}", s.host_port)));
        } else {
            parts.push((name.clone(), s.what.clone(), "(does not listen on a port)".into()));
        }
        if !s.is_static && !s.env.names.is_empty() {
            y += &format!("    env_file:\n      - path: {}\n        required: false\n", q(&if rel.is_empty() { "./.env".to_string() } else { format!("{here}/.env") }));
        }
        // the last one wins: what we set over what a detector guessed
        let set: BTreeMap<String, String> = s.set.iter().cloned().collect();
        if !set.is_empty() {
            y += "    environment:\n";
            for (k, v) in &set {
                y += &format!("      {k}: {}\n", q(v));
            }
        }
        let proxied = !s.proxy.is_empty() && backend.is_some();
        if !mine.is_empty() || proxied {
            y += "    depends_on:\n";
            for d in mine {
                y += &format!("      {}:\n        condition: service_healthy\n", d.service());
            }
            if let Some((b, _)) = backend.as_ref().filter(|_| proxied) {
                y += &format!("      {b}:\n        condition: service_started\n");
            }
        }
        y += "    security_opt:\n      - no-new-privileges:true\n";
        // a program that is done must not start again and again
        y += if s.port.is_some() { "    restart: unless-stopped\n\n" } else { "    restart: on-failure\n\n" };

        // --- Dockerfile and .dockerignore
        let proxy: String = match &backend {
            None => String::new(),
            Some((b, p)) => s
                .proxy
                .iter()
                .map(|(path, strip)| {
                    let (at, to) = if *strip { (format!("{path}/"), "/") } else { (path.clone(), "") };
                    format!("    location {at} {{\n        proxy_pass http://{b}:{p}{to};\n        proxy_http_version 1.1;\n        proxy_set_header Host $host;\n        proxy_set_header X-Real-IP $remote_addr;\n        proxy_set_header X-Forwarded-For $proxy_add_x_forwarded_for;\n        proxy_set_header X-Forwarded-Proto $scheme;\n        proxy_set_header Upgrade $http_upgrade;\n        proxy_set_header Connection \"upgrade\";\n    }}\n")
                })
                .collect(),
        };
        files.push((file, s.dockerfile.replace("@PROXY@", &proxy)));
    }
    // one ignore file for each build context
    let mut contexts: BTreeMap<PathBuf, Vec<String>> = BTreeMap::new();
    for s in &services {
        let ctx = if s.whole_project { root.to_path_buf() } else { s.dir.clone() };
        let lines = contexts.entry(ctx.clone()).or_default();
        lines.extend(s.ignore.iter().map(|i| if s.whole_project && !i.starts_with("**") { format!("**/{i}") } else { i.to_string() }));
        if !services.iter().any(|o| o.whole_project) {
            // the other programs have images of their own
            lines.extend(services.iter().filter(|o| o.dir != ctx && o.dir.starts_with(&ctx)).map(|o| slashes(o.dir.strip_prefix(&ctx).unwrap_or(&o.dir))));
        }
    }
    for (ctx, mut lines) in contexts {
        lines.sort();
        lines.dedup();
        let rel = slashes(ctx.strip_prefix(root).unwrap_or(&ctx));
        files.push((if rel.is_empty() { ".dockerignore".into() } else { format!("{rel}/.dockerignore") }, format!("{IGNORE}{}\n", lines.join("\n"))));
        // a password for a private registry would end up in the image
        if project::read(&ctx.join(".npmrc")).is_some_and(|t| t.lines().any(|l| l.contains("_authToken=") && !l.contains("${"))) {
            notes.push(format!("{}/.npmrc holds a login token that gets copied into the image: use ${{NPM_TOKEN}} there, or a build secret", ctx.display()));
        }
    }

    // --- the databases
    let sql = dump(root).filter(|_| services.iter().any(|s| s.what != "Laravel"));
    for (db, name) in &dbs {
        let (product, volume, body) = match db {
            Db::Mongo => (&versions::MONGO, "/data/db", String::new()),
            Db::Redis => (&versions::REDIS, "/data", String::new()),
            Db::Postgres => (&versions::POSTGRES, "/var/lib/postgresql/data", format!("    environment:\n      POSTGRES_USER: app\n      POSTGRES_PASSWORD: \"{PASSWORD}\"\n      POSTGRES_DB: {}\n", q(name))),
            Db::Mysql => (&versions::MYSQL, "/var/lib/mysql", format!("    environment:\n      MYSQL_USER: app\n      MYSQL_PASSWORD: \"{PASSWORD}\"\n      MYSQL_DATABASE: {}\n      MYSQL_RANDOM_ROOT_PASSWORD: \"yes\"\n", q(name))),
        };
        let v = versions.pick(product, None).cycle;
        // from 18 on the image keeps each version's data in a folder of its own, one level up
        let volume = if *db == Db::Postgres && versions::number(&v) >= Some(vec![18]) { "/var/lib/postgresql" } else { volume };
        let (tag, test) = match db {
            // not mongosh: that is a whole Node.js, too heavy to start every few seconds
            Db::Mongo => ("", r#"["CMD", "bash", "-c", "exec 3<>/dev/tcp/127.0.0.1/27017"]"#.to_string()),
            Db::Redis => ("-alpine", r#"["CMD", "redis-cli", "ping"]"#.into()),
            Db::Postgres => ("-alpine", format!(r#"["CMD", "pg_isready", "-h", "127.0.0.1", "-U", "app", "-d", {}]"#, q(name))),
            Db::Mysql => ("", r#"["CMD-SHELL", "mysqladmin ping -h 127.0.0.1 -u app -p\"$$MYSQL_PASSWORD\" --silent"]"#.into()),
        };
        let s = db.service();
        y += &format!("  {s}:\n    image: {s}:{v}{tag}\n{body}    volumes:\n      - {s}-data:{volume}\n");
        if let Some(f) = sql.as_ref().filter(|_| matches!(db, Db::Mysql | Db::Postgres)) {
            let rel = slashes(f.strip_prefix(root).unwrap_or(f));
            y += &format!("      - {}\n", q(&format!("./{rel}:/docker-entrypoint-initdb.d/init.sql:ro")));
            notes.push(format!("{rel} is loaded into the database {name:?} when {s} starts for the first time"));
        }
        y += &format!("    healthcheck:\n      test: {test}\n      interval: 5s\n      timeout: 5s\n      retries: 20\n      start_period: 20s\n    restart: unless-stopped\n\n");
        parts.push((s.into(), format!("{s}:{v}{tag}"), "(only for the other containers)".into()));
    }
    if dbs.keys().any(|d| matches!(d, Db::Postgres | Db::Mysql)) {
        notes.push("the database password is \"app\" and the database is reachable from these containers only; for a server, set COMPOSE_DB_PASSWORD in .env before the first start".into());
    }
    if !dbs.is_empty() {
        y += "volumes:\n";
        y.extend(dbs.keys().map(|d| format!("  {}-data:\n", d.service())));
    }
    files.push(("compose.yaml".into(), format!("{}\n", y.trim_end())));
    Ok(Plan { files, parts, notes })
}

/// For `docker try`: write the Dockerfiles into a copy of a project. Returns the compose file's text and the notes.
pub fn write_all(root: &Path) -> Res<(String, Vec<String>)> {
    let p = plan(root, &mut Versions::new(false), false)?;
    let mut compose = String::new();
    for (path, text) in p.files {
        if path == "compose.yaml" {
            compose = text;
        } else {
            fs::write(root.join(path), text)?;
        }
    }
    Ok((compose, p.notes))
}

/// What no image needs, whatever the language. Secrets first.
const IGNORE: &str = "\
# Secrets: given to the container when it runs, never copied into the image
**/.env
**/.env.*
!**/.env.example
**/*.pem
**/*.key
**/.aws
**/.ssh

# Made again inside the image
**/node_modules
**/coverage
**/*.log

# Not part of the program
**/.git
**/.github
**/.gitignore
**/.vscode
**/.idea
**/.DS_Store
**/Dockerfile*
**/.dockerignore
**/compose*.y*ml
**/docker-compose*.y*ml

# This project
";

/// Run inside `backend/`, with `frontend/` next to it: the name of that other folder.
fn other_half(root: &Path) -> Option<String> {
    const HALVES: [&str; 10] = ["frontend", "client", "web", "ui", "webapp", "backend", "server", "api", "front", "back"];
    let half = |p: &Path| HALVES.iter().any(|h| p.file_name().is_some_and(|n| n.eq_ignore_ascii_case(h)));
    if !half(root) || root.join(".git").exists() {
        return None;
    }
    let beside = fs::read_dir(root.parent()?).ok()?.flatten().map(|e| e.path()).find(|p| p != root && half(p) && kind(p).is_some())?;
    Some(beside.file_name()?.to_string_lossy().into_owned())
}

pub fn run(args: &[String]) -> Res {
    let (mut force, mut dry, mut offline, mut separate, mut folder) = (false, false, false, false, None);
    for a in args {
        match a.as_str() {
            "--force" | "-f" => force = true,
            "--dry-run" => dry = true,
            "--offline" => offline = true,
            "--separate" => separate = true,
            x if !x.starts_with('-') && folder.is_none() => folder = Some(x),
            x => return Err(format!("unknown argument {x:?}\n{INIT_USAGE}").into()),
        }
    }
    let here = std::path::absolute(folder.unwrap_or("."))?;
    let root = project::workspace_top(&here).unwrap_or(here.clone());
    if !root.is_dir() {
        return Err(format!("{} is not a folder", root.display()).into());
    }
    if root != here {
        println!("{} is one part of the workspace in {}, which is built as a whole", here.display(), root.display());
    }
    println!("Reading {} ...", root.display());
    let mut versions = Versions::new(offline);
    let mut plan = plan(&root, &mut versions, separate)?;
    if let Some(other) = other_half(&root) {
        plan.notes.push(format!("this is only the {} folder. For the whole project with {other}, run `docker init` one folder up", root.file_name().unwrap_or_default().to_string_lossy()));
    }

    println!("\nFound");
    let wide = |f: fn(&(String, String, String)) -> &str| plan.parts.iter().map(|p| f(p).chars().count()).max().unwrap_or(0);
    let (a, b) = (wide(|p| &p.0), wide(|p| &p.1));
    for (name, what, address) in &plan.parts {
        println!("  {name:a$}  {what:b$}  {address}");
    }
    println!("\nVersions");
    for l in &versions.report {
        println!("  {l}");
    }
    println!("\nFiles");
    let compose = ["compose.yaml", "compose.yml", "docker-compose.yaml", "docker-compose.yml"].into_iter().find(|f| root.join(f).is_file());
    let mut kept = false;
    for (path, text) in &plan.files {
        // the project's own compose file, whatever its name, is the one to keep or replace
        let path = if path == "compose.yaml" { compose.unwrap_or(path) } else { path };
        if dry {
            println!("  ----- {path}\n{text}");
        } else if root.join(path).exists() && !force {
            kept = true;
            println!("  kept     {path} (already there)");
        } else {
            fs::write(root.join(path), text).map_err(|e| format!("cannot write {path}: {e}"))?;
            println!("  wrote    {path}");
        }
    }
    if kept {
        plan.notes.push("files that were already there stay as they are; `docker init --force` replaces them".into());
    }
    if !plan.notes.is_empty() {
        println!("\nGood to know");
        for n in &plan.notes {
            println!("  - {n}");
        }
    }
    if !dry {
        println!("\nStart everything:  docker compose up --build -d");
    }
    Ok(())
}

#[cfg(test)]
mod tests;
