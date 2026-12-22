//! One function per language: look at a folder, say what runs there and write its Dockerfile.
use super::{
    onebox,
    project::{after, env, ident, port, quoted, read, slashes, sources, value, Db, Env, File},
    versions::{self as ver, number, Versions},
};
use serde_json::Value;
use std::path::{Path, PathBuf};

/// One program of the project, which becomes one image and one compose service.
pub struct Service {
    pub dir: PathBuf,
    /// "React (Vite)", for the summary
    pub what: String,
    pub dockerfile: String,
    /// The port inside the container; `None` for a program that does not listen.
    pub port: Option<u16>,
    /// The port on this computer: the one the project uses during development, so its addresses keep working.
    pub host_port: u16,
    pub dbs: Vec<Db>,
    pub env: Env,
    /// `VITE_...` and the like, built into the browser's files: (name, value)
    pub build_args: Vec<(String, String)>,
    /// Set in compose.
    pub set: Vec<(String, String)>,
    /// Built from the project's top folder, because it needs files outside its own.
    pub whole_project: bool,
    /// Paths the web server hands to the backend: (path, strip it). The Dockerfile holds `@PROXY@` for them.
    pub proxy: Vec<(String, bool)>,
    /// Extra lines for `.dockerignore`.
    pub ignore: Vec<&'static str>,
    pub notes: Vec<String>,
    /// A static site: nothing to pass at run time.
    pub is_static: bool,
    /// One page that handles all addresses itself: a server can hand it out.
    pub spa: bool,
    /// A Node.js server that can hand out a frontend, and what its code says about that.
    pub pages: Option<onebox::Pages>,
    /// Holds the frontend too, and is built from the top folder.
    pub combined: bool,
}

impl Service {
    pub fn new(dir: &Path, what: impl Into<String>, port: Option<u16>) -> Service {
        Service {
            dir: dir.into(),
            what: what.into(),
            dockerfile: String::new(),
            port,
            host_port: port.unwrap_or(0),
            dbs: vec![],
            env: Env::default(),
            build_args: vec![],
            set: vec![],
            whole_project: false,
            proxy: vec![],
            ignore: vec![],
            notes: vec![],
            is_static: false,
            spa: false,
            pages: None,
            combined: false,
        }
    }
}

/// What every detector gets.
pub struct Ctx<'a> {
    pub root: &'a Path,
    /// All folders that hold a program of their own.
    pub others: &'a [PathBuf],
    pub versions: &'a mut Versions,
}

pub fn exists(dir: &Path, f: &str) -> bool {
    dir.join(f).exists()
}

pub fn first<'a>(dir: &Path, list: &[&'a str]) -> Option<&'a str> {
    list.iter().find(|f| dir.join(f).is_file()).copied()
}

fn json(p: &Path) -> Value {
    read(p).and_then(|t| serde_json::from_str(&t).ok()).unwrap_or(Value::Null)
}

/// `["node", "server.js"]`
pub fn exec(words: &[&str]) -> String {
    Value::from(words.to_vec()).to_string().replace("\",\"", "\", \"")
}

fn dedup<T: Ord>(mut v: Vec<T>) -> Vec<T> {
    v.sort();
    v.dedup();
    v
}

/// The port a server listens on, from its `.env`, else from its code.
pub fn listen_port(env: &Env, src: &[File], patterns: &[&str], default: u16) -> u16 {
    if let Some(p) = env.values.get("PORT").and_then(|v| port(v)) {
        return p;
    }
    // the default next to PORT is meant; a number passed to listen() directly comes after that
    // ... and `port: 3306` is where its database is
    const DATABASES: [u16; 8] = [1433, 3306, 5432, 5672, 6379, 9092, 11211, 27017];
    let own = |s| port(s).filter(|p| !DATABASES.contains(p));
    patterns.iter().find_map(|pat| src.iter().find_map(|f| after(&f.text, pat).find_map(own))).unwrap_or(default)
}

/// A server that listens on localhost only cannot be reached from outside its container.
fn loopback_note(src: &[File], s: &mut Service) {
    for f in src {
        let hit = after(&f.text, ".listen(").chain(after(&f.text, ".run(")).any(|r| {
            let call = r.split(')').next().unwrap_or("");
            ["'localhost'", "\"localhost\"", "127.0.0.1"].iter().any(|h| call.contains(h))
        });
        if hit {
            s.notes.push(format!("{}: the server listens on localhost only, so nothing outside its container can reach it; listen on 0.0.0.0", f.path));
        }
    }
}

/// Database addresses written into the code cannot be changed from outside.
pub fn hardcoded_note(src: &[File], s: &mut Service) {
    for f in src {
        let schemes = ["mongodb://", "postgres://", "postgresql://", "mysql://", "redis://"];
        let fixed = f.text.lines().any(|l| schemes.iter().any(|x| l.contains(&format!("{x}localhost")) || l.contains(&format!("{x}127.0.0.1"))) && !["process.env", "environ", "getenv", "Getenv", "env("].iter().any(|e| l.contains(e)));
        let php = f.path.ends_with(".php") && ["mysqli_connect(", "new mysqli("].iter().any(|p| after(&f.text, p).any(|r| matches!(quoted(r), Some("localhost" | "127.0.0.1"))));
        let php_other = f.path.ends_with(".php") && ["host=localhost", "host=127.0.0.1"].iter().any(|h| f.text.contains(h));
        if fixed || php || php_other || (f.path.ends_with("wp-config.php") && f.text.contains("'localhost'")) {
            let host = s.dbs.first().map_or("the database's service name", |d| d.service());
            s.notes.push(format!("{}: the database address is written into the code as localhost, which inside a container is the container itself. Read it from an environment variable (host: {host})", f.path));
        }
    }
}

// ---------------------------------------------------------------- Node.js

const STATIC_KITS: [(&str, &str, &str, u16); 10] = [
    // dependency, name, output folder, development port
    ("@angular/core", "Angular", "", 4200),
    ("react-scripts", "React (Create React App)", "build", 3000),
    ("gatsby", "Gatsby", "public", 8000),
    ("@vue/cli-service", "Vue", "dist", 8080),
    ("@docusaurus/core", "Docusaurus", "build", 3000),
    ("vitepress", "VitePress", ".vitepress/dist", 5173),
    ("astro", "Astro", "dist", 4321),
    ("vite", "Vite", "dist", 5173),
    ("parcel", "Parcel", "dist", 1234),
    ("webpack", "webpack", "dist", 8080),
];
const SERVERS: [(&str, &str); 14] = [
    ("@nestjs/core", "NestJS"), ("express", "Express"), ("fastify", "Fastify"), ("koa", "Koa"), ("@hapi/hapi", "hapi"), ("hono", "Hono"), ("@apollo/server", "Apollo"), ("apollo-server", "Apollo"), ("graphql-yoga", "GraphQL Yoga"), ("restify", "restify"),
    ("polka", "Polka"), ("socket.io", "Socket.IO"), ("ws", "WebSocket"), ("elysia", "Elysia"),
];
/// Packages that compile C++ when there is no ready-made build: the full image has the compiler.
const NATIVE: [&str; 10] = ["bcrypt", "canvas", "better-sqlite3", "sqlite3", "argon2", "node-sass", "bufferutil", "utf-8-validate", "node-gyp", "isolated-vm"];

/// How packages are installed: npm, yarn, pnpm or bun, whichever made the lock file.
struct Pm {
    /// files the install step needs
    files: Vec<&'static str>,
    setup: Option<String>,
    install: &'static str,
    prune: Option<&'static str>,
    run: &'static str,
    bun: bool,
}

fn package_manager(dir: &Path, pkg: &Value, v: &Versions) -> Pm {
    let named = pkg["packageManager"].as_str().unwrap_or("").split('+').next().unwrap_or("").to_string();
    let npm_rc = first(dir, &[".npmrc"]);
    let mut files = vec!["package.json"];
    files.extend(npm_rc);
    if let Some(l) = first(dir, &["bun.lock", "bun.lockb"]) {
        files.push(l);
        return Pm { files, setup: None, install: "bun install --frozen-lockfile", prune: None, run: "bun run", bun: true };
    }
    if exists(dir, "pnpm-lock.yaml") {
        files.push("pnpm-lock.yaml");
        files.extend(first(dir, &["pnpm-workspace.yaml"]));
        let lock = read(&dir.join("pnpm-lock.yaml")).unwrap_or_default();
        let made_by = value(&lock, "lockfileVersion").and_then(|l| number(&l)).map_or(9, |l| l[0]);
        let version = if named.starts_with("pnpm@") {
            named
        } else if made_by < 6 {
            "pnpm@7".into()
        } else if made_by < 9 {
            "pnpm@8".into()
        } else {
            format!("pnpm@{}", v.installed_program("pnpm").filter(|m| *m >= 9).unwrap_or(10))
        };
        // from 11 on, a package whose install script is not approved ends the install; it stays blocked, as a warning
        return Pm { files, setup: Some(format!("RUN npm install -g {version}\nENV pnpm_config_strict_dep_builds=false")), install: "pnpm install --frozen-lockfile", prune: Some("CI=true pnpm prune --prod --ignore-scripts"), run: "pnpm run", bun: false };
    }
    if exists(dir, "yarn.lock") {
        files.push("yarn.lock");
        if read(&dir.join("yarn.lock")).is_some_and(|t| t.contains("yarn lockfile v1")) {
            // --force: some Node images already have a yarn
            return Pm { files, setup: Some("RUN npm install -g --force yarn@1".into()), install: "yarn install --frozen-lockfile", prune: Some("yarn install --frozen-lockfile --production --ignore-scripts --prefer-offline"), run: "yarn run", bun: false };
        }
        // Yarn 2 and later: corepack fetches the version the project names
        return Pm { files, setup: Some("RUN npm install -g --force corepack && corepack enable".into()), install: "yarn install --immutable", prune: None, run: "yarn run", bun: false };
    }
    if let Some(l) = first(dir, &["package-lock.json", "npm-shrinkwrap.json"]) {
        files.push(l);
        return Pm { files, setup: None, install: "npm ci", prune: Some("npm prune --omit=dev"), run: "npm run", bun: false };
    }
    if runs_on_bun(pkg) {
        return Pm { files, setup: None, install: "bun install", prune: None, run: "bun run", bun: true };
    }
    Pm { files, setup: None, install: "npm install", prune: Some("npm prune --omit=dev"), run: "npm run", bun: false }
}

/// `"start": "bun index.ts"`
fn runs_on_bun(pkg: &Value) -> bool {
    pkg["scripts"]["start"].as_str().is_some_and(|s| s.starts_with("bun "))
}

fn has_dep(pkg: &Value, name: &str) -> bool {
    ["dependencies", "devDependencies"].iter().any(|k| pkg[k][name].is_string())
}

/// A script that starts a development server, not the real thing.
fn is_dev(script: &str) -> bool {
    ["react-scripts", "vite", "ng serve", "vue-cli-service", "astro dev", "parcel", "webpack", "next dev", "nuxt dev", "concurrently", "npm-run-all"].iter().any(|d| script.contains(d))
}

const ENTRIES: [&str; 20] = [
    "server.js", "index.js", "app.js", "main.js", "server.mjs", "index.mjs", "src/server.js", "src/index.js", "src/app.js", "src/main.js", "backend/server.js", "backend/index.js", "server/index.js", "server/server.js", "bin/www",
    "server.ts", "index.ts", "src/server.ts", "src/index.ts", "src/main.ts",
];

/// How the server starts: (command, keep the development packages, needs tsx).
fn start_command(dir: &Path, pkg: &Value, bun: bool) -> Option<(Vec<String>, bool, bool)> {
    let words = |s: &str| s.split_whitespace().map(String::from).collect::<Vec<_>>();
    for name in ["start:prod", "start"] {
        let Some(script) = pkg["scripts"][name].as_str().map(str::trim) else { continue };
        if is_dev(script) {
            continue;
        }
        let simple = !script.contains(['&', '|', ';', '$', '"', '\'', '%']);
        // `nodemon server.js` restarts on changes: in an image nothing changes
        let watcher = ["nodemon ", "node --watch ", "tsx watch ", "ts-node-dev "].iter().find_map(|w| script.strip_prefix(w));
        if let Some(rest) = watcher {
            let Some(file) = rest.split_whitespace().rfind(|w| !w.starts_with('-')) else { continue };
            return Some(if file.ends_with(".ts") { (words(&format!("npx tsx {file}")), true, !has_dep(pkg, "tsx")) } else { (vec!["node".into(), file.into()], false, false) });
        }
        if simple && script.starts_with("node ") {
            return Some((words(script), false, false)); // directly, so that it gets the stop signal
        }
        // a tool from devDependencies in the script (cross-env, ts-node, ...) has to stay in the image
        let keep = script.split_whitespace().any(|w| pkg["devDependencies"][w].is_string()) || script.contains("ts-node") || script.contains("tsx");
        return Some((words(&format!("{} run {name}", if bun { "bun" } else { "npm" })), keep, false));
    }
    let main = pkg["main"].as_str().map(|m| m.trim_start_matches("./")).filter(|m| dir.join(m).is_file());
    let entry = main.or_else(|| first(dir, &ENTRIES))?;
    Some(if entry.ends_with(".ts") { (words(&format!("npx tsx {entry}")), true, !has_dep(pkg, "tsx")) } else { (vec!["node".into(), entry.into()], false, false) })
}

fn node_version(dir: &Path, root: &Path, pkg: &Value) -> Option<(String, String)> {
    for d in [dir, root] {
        for f in [".nvmrc", ".node-version"] {
            if let Some(t) = read(&d.join(f)) {
                return Some((t.trim().trim_start_matches('v').to_string(), f.into()));
            }
        }
    }
    let engines = |p: &Value| p["engines"]["node"].as_str().map(|s| (s.to_string(), "package.json".to_string()));
    engines(pkg).or_else(|| engines(&json(&root.join("package.json"))))
}

/// The top folder's package.json (or pnpm-workspace.yaml) lists this one as a member: packages are installed up there.
fn in_workspace(dir: &Path, root: &Path) -> bool {
    dir != root
        && (json(&root.join("package.json"))["workspaces"] != Value::Null || exists(root, "pnpm-workspace.yaml"))
        && first(dir, &["package-lock.json", "yarn.lock", "pnpm-lock.yaml", "bun.lock", "bun.lockb"]).is_none()
}

const TCP_NODE: &str = "require('net').connect(process.env.PORT||@PORT@,'127.0.0.1').on('connect',()=>process.exit(0)).on('error',()=>process.exit(1))";

/// `None`: a package.json that holds no program (a workspace's top folder, a library).
pub fn node(cx: &mut Ctx, dir: &Path) -> Option<Service> {
    let pkg = json(&dir.join("package.json"));
    let dep = |n: &str| has_dep(&pkg, n);
    if ["react-native", "expo", "electron"].iter().any(|d| dep(d)) {
        return None; // runs on a phone or a desktop
    }
    let server = SERVERS.iter().find(|(d, _)| dep(d));
    let kit = STATIC_KITS.iter().find(|(d, ..)| dep(d));
    let start = pkg["scripts"]["start"].as_str().unwrap_or("");
    let ssr = [("next", "Next.js"), ("nuxt", "Nuxt"), ("@sveltejs/adapter-node", "SvelteKit"), ("@astrojs/node", "Astro"), ("@remix-run/serve", "Remix"), ("@react-router/serve", "React Router"), ("@angular/ssr", "Angular")].into_iter().find(|(d, _)| dep(d));
    let has_build = pkg["scripts"]["build"].is_string();
    let bun_lock = first(dir, &["bun.lock", "bun.lockb"]).is_some() || runs_on_bun(&pkg);
    let command = start_command(dir, &pkg, bun_lock);
    let is_static = ssr.is_none() && kit.is_some() && has_build && (server.is_none() || is_dev(start) || command.is_none());
    let src = sources(dir, cx.others);
    let mut e = env(dir, &src);

    let workspace = in_workspace(dir, cx.root);
    let top = if workspace { cx.root } else { dir };
    let pm = package_manager(top, &json(&top.join("package.json")), cx.versions);
    let exports = src.iter().any(|f| f.path.starts_with("next.config") && (f.text.contains("output: 'export'") || f.text.contains("output: \"export\"")));
    let standalone = src.iter().any(|f| f.path.starts_with("next.config") && f.text.contains("standalone"));
    let is_static = is_static || (ssr.is_some_and(|s| s.0 == "next") && exports);
    if !is_static && ssr.is_none() && (command.is_none() || (server.is_none() && start.is_empty() && kit.is_none() && !ENTRIES.iter().any(|f| exists(dir, f)))) {
        return None;
    }
    let listens = ssr.is_some() || server.is_some() || src.iter().any(|f| f.text.contains(".listen(") || f.text.contains("Bun.serve(") || f.text.contains("serve({"));
    if workspace && !is_static && !listens && start.is_empty() {
        return None; // a library the other members use
    }
    if ssr.is_none() && !is_static && server.is_none() && !cx.others.iter().all(|o| o == dir || !o.starts_with(dir)) && (start.is_empty() || is_dev(start) || start.contains("--prefix") || start.contains("cd ")) {
        return None; // the top folder of a project with several parts, whose scripts only call the parts
    }

    // --- shared first stage
    let tag = if pm.bun { format!("oven/bun:{}", cx.versions.pick(&ver::BUN, None).cycle.split('.').next().unwrap_or("1")) } else { format!("node:{}", cx.versions.pick(&ver::NODE, node_version(dir, cx.root, &pkg)).cycle) };
    let slim = format!("{tag}-slim");
    let compiles = !pm.bun && NATIVE.iter().any(|n| dep(n));
    let sub = slashes(dir.strip_prefix(cx.root).unwrap_or(dir));
    let prefixes: &[&str] = &["VITE_", "REACT_APP_", "NEXT_PUBLIC_", "NUXT_PUBLIC_", "PUBLIC_", "GATSBY_", "VUE_APP_"];
    let mut args: Vec<(String, String)> = e.names.iter().filter(|n| prefixes.iter().any(|p| n.starts_with(p)) && *n != "PUBLIC_URL").map(|n| (n.clone(), e.values.get(n).cloned().unwrap_or_default())).collect();
    e.names.retain(|n| !args.iter().any(|(a, _)| a == n));
    // no .env for it: what the code falls back to, `import.meta.env.VITE_API || "http://..."`
    for (k, v) in args.iter_mut().filter(|(_, v)| v.is_empty()) {
        let used = format!("env.{k}");
        let fallback = src.iter().find_map(|f| after(&f.text, &used).find_map(|r| r.trim_start().strip_prefix("||").or(r.trim_start().strip_prefix("??")).and_then(quoted)));
        *v = fallback.filter(|t| !t.contains(['$', '\n'])).unwrap_or("").to_string();
    }

    let mut d = String::from("# Build\n");
    d += &format!("FROM {} AS build\n", if compiles { &tag } else { &slim });
    let prisma = dep("prisma") || dep("@prisma/client");
    if prisma && !compiles {
        d += "RUN apt-get update && apt-get install -y --no-install-recommends openssl ca-certificates && rm -rf /var/lib/apt/lists/*\n";
    }
    if let Some(s) = &pm.setup {
        d += &format!("{s}\n");
    }
    d += "WORKDIR /app\n";
    let hooks = ["preinstall", "install", "postinstall", "prepare"].iter().any(|h| pkg["scripts"][h].is_string());
    if workspace || hooks || pm.setup.as_ref().is_some_and(|s| s.contains("corepack")) || exists(top, "patches") {
        d += &format!("COPY . .\nRUN {}\n", pm.install); // the install step needs more than the package files
    } else {
        d += &format!("COPY {} ./\nRUN {}\nCOPY . .\n", pm.files.join(" "), pm.install);
    }
    for (a, _) in &args {
        d += &format!("ARG {a}\nENV {a}=${a}\n");
    }
    if workspace {
        d += &format!("WORKDIR /app/{sub}\n");
    }
    if prisma {
        // generating the client only needs the variable to be there
        d += &format!("RUN DATABASE_URL=${{DATABASE_URL:-postgresql://build}} {} prisma generate\n", if pm.bun { "bunx" } else { "npx" });
    }
    // a build script that builds the other parts is their Dockerfiles' business
    let script = pkg["scripts"]["build"].as_str().unwrap_or("");
    let foreign = ["--prefix", "cd ", "client", "frontend"].iter().any(|w| script.contains(w)) && cx.others.iter().any(|o| o != dir && o.starts_with(dir));
    let builds = has_build && !foreign;
    if builds {
        let name = pkg["name"].as_str().unwrap_or("");
        d += &if workspace && has_dep(&json(&cx.root.join("package.json")), "turbo") {
            format!("RUN npx turbo run build --filter={name}\n")
        } else if workspace && pm.run.starts_with("pnpm") {
            format!("RUN pnpm --filter \"{name}...\" run build\n") // the packages it uses first
        } else if workspace {
            "RUN cd /app && npm run build --workspaces --if-present\n".into()
        } else {
            format!("RUN {} build\n", pm.run)
        };
    }

    // --- a site: files for a web server
    if is_static {
        let (kit_dep, label, out, dev_port) = kit.copied().unwrap_or(("next", "Next.js (static export)", "out", 3000));
        let label = if kit_dep == "vite" { ["react", "vue", "svelte", "solid-js", "preact"].iter().find(|f| dep(f)).map_or("Vite".into(), |f| format!("{} (Vite)", match *f { "react" => "React", "vue" => "Vue", "svelte" => "Svelte", "preact" => "Preact", _ => "Solid" })) } else { label.to_string() };
        let mut s = Service::new(dir, label, Some(80));
        s.host_port = dev_port;
        s.is_static = true;
        s.spa = ["@angular/core", "react-scripts", "@vue/cli-service", "vite", "parcel", "webpack"].contains(&kit_dep);
        s.whole_project = workspace;
        let mut out = out.to_string();
        for f in src.iter().filter(|f| ["vite.config", "vue.config", "astro.config"].iter().any(|c| f.path.starts_with(c))) {
            if let Some(o) = after(&f.text, "outDir:").next().and_then(quoted) {
                out = o.trim_start_matches("./").trim_end_matches('/').to_string();
            }
            if let Some(p) = after(&f.text, "port:").find_map(port) {
                s.host_port = p;
            }
            if let Some(block) = after(&f.text, "proxy:").next() {
                for (i, _) in block.match_indices(['\'', '"']) {
                    if let Some(path) = quoted(&block[i..]).filter(|p| p.starts_with('/') && p.len() > 1 && p[1..].chars().all(|c| c.is_ascii_alphanumeric() || "/_-.".contains(c))) {
                        let strip = block.contains(&format!("replace(/^\\{path}/"));
                        if block[i + path.len() + 2..].trim_start().starts_with(':') {
                            s.proxy.push((path.into(), strip));
                        }
                    }
                }
            }
        }
        if pkg["proxy"].is_string() {
            s.proxy.push(("/api".into(), false));
        }
        s.proxy = dedup(std::mem::take(&mut s.proxy));
        // Angular's folder depends on its version and the project's name: take the one with the page
        let from = if kit_dep == "@angular/core" {
            d += "RUN mkdir /site && cp -r \"$(dirname \"$(find dist -name 'index*.html' | head -n 1)\")\"/. /site && [ -f /site/index.html ] || mv /site/index.csr.html /site/index.html\n";
            "/site".to_string()
        } else if workspace {
            format!("/app/{sub}/{out}")
        } else {
            format!("/app/{out}")
        };
        d += &nginx(cx, &format!("COPY --from=build {from} /usr/share/nginx/html"), true);
        s.dockerfile = d;
        s.build_args = args;
        s.env = e;
        let fixed = |f: &&File| !f.path.contains("config") && !f.path.contains("test") && f.text.lines().any(|l| l.contains("http://localhost:") && !l.contains("env.") && !l.trim_start().starts_with("//"));
        if let Some(f) = src.iter().find(fixed) {
            s.notes.push(format!("{}: an address with localhost is written into the frontend's code, so it only works on this computer. Use a path like /api, or a variable", f.path));
        }
        return Some(s);
    }

    // --- a server
    let (ssr_dep, label) = ssr.or(server.copied()).unwrap_or(("", "Node.js"));
    let default_port = if ssr_dep == "@astrojs/node" { 4321 } else { 3000 };
    let p = if ssr.is_some() { e.values.get("PORT").and_then(|v| port(v)).unwrap_or(default_port) } else { listen_port(&e, &src, &["process.env.PORT", "Bun.env.PORT", "PORT =", "port =", "port:", ".listen("], default_port) };
    let mut s = Service::new(dir, label, listens.then_some(p)); // a bot or a job has no port
    s.whole_project = workspace;
    // the helper uses the Express that is installed
    if ssr.is_none() && !pm.bun && (pkg["dependencies"]["express"].is_string() || (pkg["dependencies"]["@nestjs/platform-express"].is_string() && !pm.run.starts_with("pnpm"))) {
        s.pages = Some(onebox::pages(&src, &if workspace { format!("/app/{sub}") } else { "/app".into() }));
    }
    let (mut cmd, mut keep, tsx) = command.unwrap_or((vec![], false, false));
    let fixed: Option<&[&str]> = match ssr_dep {
        "next" if standalone => Some(&["node", "server.js"]),
        "next" => Some(&["node_modules/.bin/next", "start"]),
        "nuxt" => Some(&["node", ".output/server/index.mjs"]),
        "@sveltejs/adapter-node" => Some(&["node", "build"]),
        "@astrojs/node" => Some(&["node", "dist/server/entry.mjs"]),
        _ => None,
    };
    if let Some(f) = fixed {
        cmd = f.iter().map(|w| w.to_string()).collect();
        keep = false;
    }
    if tsx {
        d += "RUN npm install --no-save tsx\n";
    }
    let bundled = match ssr_dep {
        "next" if standalone && !workspace => Some("/app/.next/standalone ./\nCOPY --from=build --chown=node:node /app/.next/static ./.next/static"),
        "nuxt" if !workspace => Some("/app/.output ./.output"),
        _ => None,
    };
    if bundled.is_none() && !keep && !workspace && let Some(prune) = pm.prune {
        d += &format!("RUN {prune}\n");
    }
    let user = if pm.bun { "bun" } else { "node" };
    d += &format!("\n# Run\nFROM {slim}\n");
    if prisma {
        d += "RUN apt-get update && apt-get install -y --no-install-recommends openssl ca-certificates && rm -rf /var/lib/apt/lists/*\n";
    }
    d += &format!("ENV NODE_ENV=production{}{}\nWORKDIR /app\n", if listens { format!(" PORT={p}") } else { String::new() }, if ssr.is_some() { " HOST=0.0.0.0 HOSTNAME=0.0.0.0" } else { "" });
    match bundled {
        Some(b) => {
            d += &format!("COPY --from=build --chown={user}:{user} {b}\n");
            if ssr_dep == "next" && exists(dir, "public") {
                d += "COPY --from=build --chown=node:node /app/public ./public\n";
            }
        }
        None => d += &format!("COPY --from=build --chown={user}:{user} /app ./\n"),
    }
    if workspace {
        d += &format!("WORKDIR /app/{sub}\n");
        if ssr_dep == "next" && !standalone {
            cmd = vec!["npx".into(), "next".into(), "start".into()];
        }
    }
    d += &format!("USER {user}\n");
    if listens {
        let check = TCP_NODE.replace("@PORT@", &p.to_string());
        s.set.push(("PORT".into(), p.to_string()));
        d += &format!("EXPOSE {p}\nHEALTHCHECK --interval=30s --timeout=5s --start-period=30s CMD {}\n", exec(&[if pm.bun { "bun" } else { "node" }, "-e", &check]));
    }
    let cmd: Vec<&str> = cmd.iter().map(String::as_str).collect();
    d += &format!("CMD {}\n", exec(&cmd));
    s.dockerfile = d;
    s.build_args = args;
    for (names, db) in [(&["mongoose", "mongodb"][..], Db::Mongo), (&["pg", "postgres", "@neondatabase/serverless"], Db::Postgres), (&["mysql", "mysql2", "mariadb"], Db::Mysql), (&["redis", "ioredis", "bullmq", "bull", "connect-redis"], Db::Redis)] {
        if names.iter().any(|n| pkg["dependencies"][n].is_string()) {
            s.dbs.push(db);
        }
    }
    if let Some(schema) = src.iter().find(|f| f.path.ends_with(".prisma") && f.text.contains("datasource")) {
        let kind = after(&schema.text, "datasource").next().and_then(|t| value(t, "provider")).unwrap_or_default();
        s.dbs.extend(match kind.as_str() { "postgresql" | "postgres" => Some(Db::Postgres), "mysql" => Some(Db::Mysql), "mongodb" => Some(Db::Mongo), _ => None });
        s.notes.push(format!("Prisma: create the tables with `docker compose exec @SERVICE@ npx prisma {}`", if exists(dir, "prisma/migrations") { "migrate deploy" } else { "db push" }));
    }
    s.dbs = dedup(std::mem::take(&mut s.dbs));
    s.env = e;
    if builds {
        s.ignore.extend(["dist", "build", ".next", ".nuxt", ".output", ".svelte-kit"]);
    }
    if exists(dir, "uploads") {
        s.notes.push("uploads/ lives inside the container and is lost when the container is replaced: mount a volume there if these files matter".into());
    }
    loopback_note(&src, &mut s);
    hardcoded_note(&src, &mut s);
    Some(s)
}

/// The web server stage. `app`: unknown addresses get index.html, because the page itself handles them.
fn nginx(cx: &mut Ctx, copy: &str, app: bool) -> String {
    let v = cx.versions.pick(&ver::NGINX, None).cycle;
    format!(
        "\n# Run\nFROM nginx:{v}-alpine\nCOPY <<'EOF' /etc/nginx/conf.d/default.conf\nserver {{\n    listen 80;\n    root /usr/share/nginx/html;\n    server_tokens off;\n    client_max_body_size 50m;\n    gzip on;\n    gzip_types text/css application/javascript application/json image/svg+xml;\n@PROXY@    location / {{\n        try_files $uri $uri/ {};\n    }}\n}}\nEOF\n{copy}\nEXPOSE 80\nHEALTHCHECK --interval=30s --timeout=5s CMD [\"wget\", \"-q\", \"-O\", \"/dev/null\", \"http://127.0.0.1/\"]\n",
        if app { "/index.html" } else { "=404" }
    )
}

/// Plain HTML files.
pub fn site(cx: &mut Ctx, dir: &Path) -> Service {
    let mut s = Service::new(dir, "HTML site", Some(80));
    s.host_port = 8080;
    s.is_static = true;
    s.spa = true;
    s.dockerfile = nginx(cx, "COPY . /usr/share/nginx/html", false).trim_start().to_string();
    s
}

// ---------------------------------------------------------------- PHP

/// Extensions the official image does not have: (name, Debian packages, from PECL)
const PHP_EXT: [(&str, &str, bool); 22] = [
    ("pdo_mysql", "", false), ("mysqli", "", false), ("pdo_pgsql", "libpq-dev", false), ("pgsql", "libpq-dev", false), ("gd", "libpng-dev libjpeg62-turbo-dev libfreetype6-dev libwebp-dev", false), ("zip", "libzip-dev", false), ("intl", "libicu-dev", false),
    ("bcmath", "", false), ("exif", "", false), ("pcntl", "", false), ("sockets", "", false), ("calendar", "", false), ("gettext", "", false), ("soap", "libxml2-dev", false), ("xsl", "libxslt1-dev", false), ("gmp", "libgmp-dev", false), ("ftp", "libssl-dev", false),
    ("redis", "", true), ("mongodb", "libssl-dev", true), ("imagick", "libmagickwand-dev", true), ("apcu", "", true), ("bz2", "libbz2-dev", false),
];
/// Code that only works with an extension.
const PHP_USES: [(&str, &str); 19] = [
    ("mysqli", "mysqli"), ("mysql:host", "pdo_mysql"), ("mysql:dbname", "pdo_mysql"), ("pgsql:", "pdo_pgsql"), ("pg_connect", "pgsql"), ("imagecreate", "gd"), ("ZipArchive", "zip"), ("NumberFormatter", "intl"), ("IntlDateFormatter", "intl"), ("Collator", "intl"), ("bcadd(", "bcmath"),
    ("bcmul(", "bcmath"), ("bcdiv(", "bcmath"), ("SoapClient", "soap"), ("exif_read_data", "exif"), ("new Redis(", "redis"), ("new \\Redis(", "redis"), ("MongoDB\\", "mongodb"), ("pcntl_", "pcntl"),
];

pub fn php(cx: &mut Ctx, dir: &Path) -> Service {
    let composer = json(&dir.join("composer.json"));
    let has_composer = composer.is_object();
    let req = |n: &str| composer["require"][n].is_string();
    let src = sources(dir, cx.others);
    let e = env(dir, &src);
    let laravel = exists(dir, "artisan");
    let wordpress = exists(dir, "wp-load.php") || exists(dir, "wp-config.php");
    let what = if laravel { "Laravel" } else if req("symfony/framework-bundle") { "Symfony" } else if wordpress { "WordPress" } else if req("slim/slim") { "Slim" } else { "PHP" };
    let mut s = Service::new(dir, what, Some(80));
    s.host_port = if laravel { 8000 } else { 8080 };

    let wanted = composer["require"]["php"].as_str().map(|v| (v.to_string(), "composer.json".to_string()));
    let pick = cx.versions.pick(&ver::PHP, wanted);

    // --- extensions: asked for by the project, by its packages, or used in the code
    let mut ext: Vec<String> = vec![];
    let mut ask = |reqs: &Value| ext.extend(reqs.as_object().into_iter().flatten().filter_map(|(k, _)| k.strip_prefix("ext-").map(|x| x.to_ascii_lowercase())));
    ask(&composer["require"]);
    for p in json(&dir.join("composer.lock"))["packages"].as_array().into_iter().flatten() {
        ask(&p["require"]);
    }
    for (code, x) in PHP_USES {
        if src.iter().any(|f| f.path.ends_with(".php") && f.text.contains(code) && !(laravel && f.path.starts_with("config/"))) {
            ext.push(x.into());
        }
    }
    let conn = e.values.get("DB_CONNECTION").map(String::as_str).unwrap_or("");
    let url = e.values.get("DATABASE_URL").map(String::as_str).unwrap_or("");
    if ["mysql", "mariadb"].contains(&conn) || url.starts_with("mysql") {
        ext.push("pdo_mysql".into());
    } else if conn == "pgsql" || url.starts_with("postgres") {
        ext.push("pdo_pgsql".into());
    }
    if wordpress {
        ext.extend(["mysqli", "gd", "zip", "intl", "exif"].map(String::from));
    }
    if laravel {
        ext.extend(["bcmath", "pcntl"].map(String::from)); // money rules and queue workers
    }
    if e.values.get("REDIS_CLIENT").is_some_and(|c| c == "phpredis") && ["CACHE_STORE", "CACHE_DRIVER", "SESSION_DRIVER", "QUEUE_CONNECTION"].iter().any(|k| e.values.get(*k).is_some_and(|v| v == "redis")) {
        ext.push("redis".into());
    }
    let known: Vec<_> = PHP_EXT.iter().filter(|(n, ..)| ext.iter().any(|x| x == n)).collect();
    let builtin = ["ctype", "curl", "date", "dom", "fileinfo", "filter", "ftp", "hash", "iconv", "json", "libxml", "mbstring", "openssl", "pcre", "pdo", "pdo_sqlite", "phar", "posix", "random", "reflection", "session", "simplexml", "sodium", "spl", "sqlite3", "tokenizer", "xml", "xmlreader", "xmlwriter", "zlib", "zend-opcache", "opcache"];
    for x in dedup(ext.clone()) {
        if !known.iter().any(|(n, ..)| *n == x) && !builtin.contains(&x.as_str()) {
            s.notes.push(format!("the project asks for the PHP extension {x:?}, which is not added automatically: install it in the Dockerfile"));
        }
    }

    // --- the image
    let assets = exists(dir, "package.json") && json(&dir.join("package.json"))["scripts"]["build"].is_string();
    let mut d = String::new();
    if assets {
        let pkg = json(&dir.join("package.json"));
        let pm = package_manager(dir, &pkg, cx.versions);
        let image = if pm.bun { "oven/bun:1-slim".into() } else { format!("node:{}-slim", cx.versions.pick(&ver::NODE, node_version(dir, cx.root, &pkg)).cycle) };
        let setup = pm.setup.as_ref().map(|s| format!("{s}\n")).unwrap_or_default();
        d += &format!("# CSS and JavaScript\nFROM {image} AS assets\n{setup}WORKDIR /app\nCOPY . .\nRUN {} && {} build\n\n", pm.install, pm.run);
    }
    d += &format!("# PHP with Apache and the extensions this project uses\nFROM php:{}-apache AS base\n", pick.cycle);
    let mut apt = dedup(known.iter().flat_map(|(_, p, _)| p.split_whitespace()).collect::<Vec<_>>());
    if has_composer {
        apt.push("unzip"); // Composer unpacks with it
    }
    let mut run = vec![];
    if !apt.is_empty() {
        run.push(format!("apt-get update && apt-get install -y --no-install-recommends {} && rm -rf /var/lib/apt/lists/*", apt.join(" ")));
    }
    if known.iter().any(|(n, ..)| *n == "gd") {
        run.push("docker-php-ext-configure gd --with-freetype --with-jpeg --with-webp".into());
    }
    let mut own: Vec<&str> = known.iter().filter(|k| !k.2).map(|k| k.0).collect();
    if number(&pick.cycle) < number("8.5") {
        own.push("opcache"); // part of PHP itself from 8.5 on
    }
    if !own.is_empty() {
        run.push(format!("docker-php-ext-install -j\"$(nproc)\" {}", own.join(" ")));
    }
    let pecl: Vec<&str> = known.iter().filter(|k| k.2).map(|k| k.0).collect();
    if !pecl.is_empty() {
        run.push(format!("pecl install {0} && docker-php-ext-enable {0}", pecl.join(" ")));
    }
    let public = ["public", "web", "htdocs", "www"].into_iter().find(|p| exists(dir, &format!("{p}/index.php"))).filter(|_| !wordpress && !exists(dir, "index.php") || laravel);
    if let Some(p) = public {
        run.push(format!("sed -ri 's!/var/www/html!/var/www/html/{p}!' /etc/apache2/sites-available/000-default.conf"));
    }
    run.push("a2enmod rewrite headers".into());
    run.push("mv \"$PHP_INI_DIR/php.ini-production\" \"$PHP_INI_DIR/php.ini\"".into());
    d += &run.iter().map(|r| format!("RUN {r}\n")).collect::<String>();
    if has_composer {
        // the lock file was made for an older PHP than the oldest supported one
        let relax = if pick.forced { " --ignore-platform-req=php+" } else { "" };
        d += "\n# PHP packages\nFROM base AS packages\nCOPY --from=composer:2 /usr/bin/composer /usr/bin/composer\nENV COMPOSER_ALLOW_SUPERUSER=1\nWORKDIR /var/www/html\nCOPY . .\n";
        if laravel {
            d += "RUN mkdir -p bootstrap/cache storage/logs storage/framework/cache/data storage/framework/sessions storage/framework/views\n";
        }
        d += &format!("RUN composer install --no-dev --no-interaction --prefer-dist --optimize-autoloader{relax}\n");
    }
    d += "\n# Run\nFROM base\n";
    d += if has_composer { "COPY --from=packages /var/www/html /var/www/html\n" } else { "COPY . /var/www/html\n" };
    if assets {
        let out = if exists(dir, "webpack.config.js") || !laravel { "public" } else { "public/build" };
        d += &format!("COPY --from=assets /app/{out} /var/www/html/{out}\n");
    }
    // the web server's user may write only where the program keeps files
    let sqlite = laravel && (conn == "sqlite" || conn.is_empty());
    if sqlite {
        d += "RUN touch database/database.sqlite && chown -R www-data:www-data database\n";
        s.notes.push("Laravel uses SQLite: the data is lost when the container is replaced. Set DB_CONNECTION=mysql in .env and run `docker init --force` to get a database with a volume".into());
    }
    let writable: Vec<&str> = if laravel { vec!["storage", "bootstrap/cache"] } else { ["var", "cache", "uploads", "wp-content", "tmp", "logs"].into_iter().filter(|w| exists(dir, w)).collect() };
    if !writable.is_empty() {
        d += &format!("RUN chown -R www-data:www-data {}\n", writable.join(" "));
    }
    d += "EXPOSE 80\nHEALTHCHECK --interval=30s --timeout=5s --start-period=15s CMD [\"php\", \"-r\", \"exit(@fsockopen('127.0.0.1', 80) ? 0 : 1);\"]\n";
    s.dockerfile = d;

    let uses = |x: &[&str]| known.iter().any(|(n, ..)| x.contains(n));
    match conn {
        "mysql" | "mariadb" => s.dbs.push(Db::Mysql),
        "pgsql" => s.dbs.push(Db::Postgres),
        "" if !laravel => {
            if uses(&["mysqli", "pdo_mysql"]) {
                s.dbs.push(Db::Mysql);
            }
            if uses(&["pgsql", "pdo_pgsql"]) {
                s.dbs.push(Db::Postgres);
            }
        }
        _ => {}
    }
    if uses(&["mongodb"]) {
        s.dbs.push(Db::Mongo);
    }
    if uses(&["redis"]) || (req("predis/predis") && e.names.iter().any(|n| n.starts_with("REDIS"))) {
        s.dbs.push(Db::Redis);
    }
    s.dbs = dedup(std::mem::take(&mut s.dbs));
    if laravel {
        if e.values.get("APP_KEY").is_none_or(|k| k.is_empty()) || !e.file {
            s.notes.push("Laravel needs APP_KEY in .env: run `php artisan key:generate`".into());
        }
        s.notes.push("create the tables with `docker compose exec @SERVICE@ php artisan migrate --force`".into());
        s.ignore.extend(["public/build", "public/hot", "storage/logs/*", "bootstrap/cache/*.php"]);
    }
    if has_composer {
        s.ignore.push("vendor");
    }
    s.env = e;
    if !laravel {
        hardcoded_note(&src, &mut s);
    }
    s
}

// ---------------------------------------------------------------- Python

pub fn python(cx: &mut Ctx, dir: &Path) -> Service {
    let src = sources(dir, cx.others);
    let e = env(dir, &src);
    let req_text = read(&dir.join("requirements.txt")).unwrap_or_default();
    let project = read(&dir.join("pyproject.toml")).unwrap_or_default();
    let pipfile = read(&dir.join("Pipfile")).unwrap_or_default();
    let all = format!("{req_text}\n{project}\n{pipfile}").to_ascii_lowercase();
    // a package name at the start of a line or a string: `flask==3`, `"flask>=3"`, `flask = "*"`
    let has = |n: &str| after(&all, n).zip(all.match_indices(n)).any(|(rest, (i, _))| !rest.starts_with(|c: char| c.is_ascii_alphanumeric() || "-_.".contains(c)) && (i == 0 || "\n\"' ".contains(all[..i].chars().last().unwrap_or('\n'))));

    let wanted = read(&dir.join(".python-version")).map(|t| (t.trim().to_string(), ".python-version".to_string())).or_else(|| value(&project, "requires-python").or_else(|| value(&project, "python")).map(|v| (v, "pyproject.toml".into()))).or_else(|| value(&pipfile, "python_version").map(|v| (v, "Pipfile".into()))).or_else(|| read(&dir.join("runtime.txt")).map(|t| (t.trim().trim_start_matches("python-").to_string(), "runtime.txt".into())));
    let v = cx.versions.pick(&ver::PYTHON, wanted).cycle;

    // --- what runs
    let py = |f: &&File| f.path.ends_with(".py");
    // (file, variable) of `app = FastAPI(`
    let app = |class: &str| src.iter().filter(py).find_map(|f| f.text.lines().find_map(|l| { let (name, rest) = l.split_once('=')?; (rest.trim_start().split(['(', '.']).any(|w| w == class) && !l.starts_with([' ', '\t'])).then(|| (f, ident(name.split(':').next().unwrap_or("").trim()).to_string())) }));
    let module = |f: &File| f.path.trim_end_matches(".py").replace('/', ".");
    // imports inside a sub-folder are either relative to the project or to that folder: ask the code
    let place = |f: &File| -> (Option<String>, String) {
        let Some((folder, file)) = f.path.rsplit_once('/') else { return (None, module(f)) };
        let top = folder.split('/').next().unwrap_or("");
        let package = dir.join(folder).join("__init__.py").exists() || f.text.contains("from .") || f.text.contains(&format!("from {top}.")) || f.text.contains(&format!("from {top} ")) || f.text.contains(&format!("import {top}."));
        if package { (None, module(f)) } else { (Some(folder.into()), file.trim_end_matches(".py").into()) }
    };
    let mut extra = vec![];
    let own_port = |f: &File, d: u16| e.values.get("PORT").and_then(|v| port(v)).or_else(|| after(&f.text, "port=").chain(after(&f.text, "port =")).find_map(port)).unwrap_or(d);
    let words = |l: &[&str]| l.iter().map(|w| w.to_string()).collect::<Vec<_>>();
    let wsgi = src.iter().find(|f| f.path.ends_with("wsgi.py"));
    let (what, p, cmd, notes) = if exists(dir, "manage.py") {
        if !has("gunicorn") {
            extra.push("gunicorn");
        }
        let m = wsgi.map(&module).unwrap_or("config.wsgi".into());
        let shell = format!("python manage.py migrate --noinput && exec gunicorn {m} --bind 0.0.0.0:8000 --workers 2");
        ("Django", Some(8000), vec!["sh".into(), "-c".into(), shell], vec!["Django: put localhost (and your domain) in ALLOWED_HOSTS. With DEBUG=False, static files need WhiteNoise or a web server in front".to_string()])
    } else if let Some((f, var)) = app("FastAPI") {
        if !has("uvicorn") && !all.contains("fastapi[") {
            extra.push("uvicorn");
        }
        let (folder, m) = place(f);
        let p = own_port(f, 8000);
        let mut c = words(&["uvicorn", &format!("{m}:{var}"), "--host", "0.0.0.0", "--port", &p.to_string()]);
        c.extend(folder.into_iter().flat_map(|d| ["--app-dir".to_string(), d]));
        ("FastAPI", Some(p), c, vec![])
    } else if has("streamlit") {
        let f = src.iter().filter(py).find(|f| f.text.contains("import streamlit")).map_or("app.py", |f| f.path.as_str());
        ("Streamlit", Some(8501), words(&["streamlit", "run", f, "--server.address=0.0.0.0", "--server.port=8501"]), vec![])
    } else if let Some((f, var)) = app("Flask").or_else(|| src.iter().find(|f| f.text.contains("def create_app(")).map(|f| (f, "create_app()".into()))) {
        if !has("gunicorn") {
            extra.push("gunicorn");
        }
        let (folder, m) = place(f);
        let p = own_port(f, 5000);
        let mut c = words(&["gunicorn", &format!("{}:{var}", m.trim_end_matches(".__init__")), "--bind", &format!("0.0.0.0:{p}"), "--workers", "2"]);
        c.extend(folder.into_iter().flat_map(|d| ["--chdir".to_string(), d]));
        ("Flask", Some(p), c, vec![])
    } else if has("gradio") && src.iter().filter(py).any(|f| f.text.contains(".launch(")) {
        let f = src.iter().filter(py).find(|f| f.text.contains(".launch(")).map_or("app.py", |f| f.path.as_str());
        ("Gradio", Some(7860), words(&["python", f]), vec![])
    } else {
        let f = first(dir, &["main.py", "app.py", "run.py", "bot.py", "server.py", "__main__.py", "src/main.py"]).or_else(|| src.iter().filter(py).find(|f| f.text.contains("__main__")).map(|f| f.path.as_str()));
        let notes = if f.is_none() { vec!["no entry file found (main.py, app.py, ...): set the CMD in the Dockerfile".to_string()] } else { vec![] };
        let serves = src.iter().filter(py).find(|f| ["aiohttp import web", "web.run_app", "import tornado", "tornado.web", "import bottle", "from bottle", "from sanic", "http.server", "socketserver", "asyncio.start_server", "FastMCP("].iter().any(|k| f.text.contains(k)));
        let p = serves.map(|f| e.values.get("PORT").and_then(|v| port(v)).or_else(|| ["port=", "port =", ".listen(", "PORT =", "0.0.0.0\", ", "0.0.0.0', ", "\"\", ", "'', ", "PORT\", ", "PORT', "].iter().find_map(|k| after(&f.text, k).find_map(port))).unwrap_or(if f.text.contains("bottle") || f.text.contains("aiohttp") { 8080 } else { 8000 }));
        ("Python", p, words(&["python", f.unwrap_or("main.py")]), notes)
    };
    let mut s = Service::new(dir, what, p);
    s.notes = notes;

    // --- packages, installed into /venv by whichever tool the project uses
    let add = if extra.is_empty() { String::new() } else { format!("RUN pip install --no-cache-dir {}\n", extra.join(" ")) };
    let mut d = format!("# Packages (this image has the compilers some of them need)\nFROM python:{v} AS build\nRUN python -m venv /venv\nENV VIRTUAL_ENV=/venv PATH=/venv/bin:$PATH\nWORKDIR /app\n");
    if exists(dir, "uv.lock") {
        d += "RUN pip install --no-cache-dir uv\nCOPY pyproject.toml uv.lock ./\nRUN uv sync --active --frozen --no-dev --no-install-project\n";
        // uv makes the environment exact, itself included
        d += &if extra.is_empty() { String::new() } else { format!("RUN python -m ensurepip && python -m pip install --no-cache-dir {}\n", extra.join(" ")) };
    } else {
        if exists(dir, "poetry.lock") {
            d += "RUN /usr/local/bin/pip install --no-cache-dir poetry\nCOPY pyproject.toml poetry.lock ./\nRUN /usr/local/bin/poetry install --only main --no-root --no-interaction\n";
        } else if exists(dir, "requirements.txt") {
            let windows: Vec<&str> = ["pywin32", "pywinpty", "pyreadline3", "wincertstore", "win32-setctime", "pywin32-ctypes"].into_iter().filter(|w| req_text.to_ascii_lowercase().lines().any(|l| l.starts_with(w) && !l.contains(';'))).collect();
            // `-r base.txt`, `-c constraints.txt` and `-e .` need more files than this one
            if req_text.lines().any(|l| l.trim_start().starts_with("-r") || l.trim_start().starts_with("-c") || l.trim_start().starts_with("-e") || l.trim_start().starts_with('.')) {
                d += "COPY . .\n";
            } else {
                d += "COPY requirements.txt ./\n";
            }
            if windows.is_empty() {
                d += "RUN pip install --no-cache-dir -r requirements.txt\n";
            } else {
                s.notes.push(format!("requirements.txt lists packages that exist only on Windows ({}): the image leaves them out", windows.join(", ")));
                d += &format!("RUN python -c \"import pip._internal.utils.encoding as e; print(e.auto_decode(open('requirements.txt','rb').read()))\" | grep -viE '^({})[=<>~ ]' > /tmp/requirements.txt && pip install --no-cache-dir -r /tmp/requirements.txt\n", windows.join("|"));
            }
        } else if exists(dir, "Pipfile.lock") {
            d += "RUN /usr/local/bin/pip install --no-cache-dir pipenv\nCOPY Pipfile Pipfile.lock ./\nRUN /usr/local/bin/pipenv sync\n";
        } else if exists(dir, "pyproject.toml") {
            d += "COPY . .\nRUN pip install --no-cache-dir .\n";
        } else {
            s.notes.push("no requirements.txt: packages the program imports are not installed. Make one with `pip freeze > requirements.txt`".into());
        }
        d += &add;
    }
    let mut libs = vec![];
    if has("psycopg2") || has("psycopg") {
        libs.push("libpq5");
    }
    if has("mysqlclient") {
        libs.push("libmariadb3");
    }
    if has("opencv-python") || has("opencv-contrib-python") {
        libs.extend(["libgl1", "libglib2.0-0"]);
    }
    d += &format!("\n# Run\nFROM python:{v}-slim\n");
    if !libs.is_empty() {
        d += &format!("RUN apt-get update && apt-get install -y --no-install-recommends {} && rm -rf /var/lib/apt/lists/*\n", libs.join(" "));
    }
    d += "RUN useradd --create-home app\nENV PATH=/venv/bin:$PATH PYTHONUNBUFFERED=1 PYTHONDONTWRITEBYTECODE=1\nWORKDIR /app\nRUN chown app:app /app\nCOPY --from=build /venv /venv\nCOPY --chown=app:app . .\nUSER app\n";
    if let Some(p) = p {
        let check = format!("import socket; socket.create_connection(('127.0.0.1', {p}), 3)");
        d += &format!("EXPOSE {p}\nHEALTHCHECK --interval=30s --timeout=5s --start-period=30s CMD {}\n", exec(&["python", "-c", &check]));
    }
    d += &format!("CMD {}\n", exec(&cmd.iter().map(String::as_str).collect::<Vec<_>>()));
    s.dockerfile = d;
    for (names, db) in [(&["pymongo", "motor", "mongoengine", "beanie", "djongo"][..], Db::Mongo), (&["psycopg2", "psycopg2-binary", "psycopg", "asyncpg"], Db::Postgres), (&["mysqlclient", "pymysql", "mysql-connector-python", "aiomysql"], Db::Mysql), (&["redis", "celery", "django-redis"], Db::Redis)] {
        if names.iter().any(|n| has(n) || all.contains(&format!("{n}["))) {
            s.dbs.push(db);
        }
    }
    s.ignore.extend(["**/__pycache__", "**/*.pyc", "venv", "env", "*.sqlite3", "staticfiles"]);
    s.env = e;
    hardcoded_note(&src, &mut s);
    s
}

// ---------------------------------------------------------------- Go, Rust, Java, .NET, Ruby

/// Is the port open? For images with bash but no curl.
pub fn bash_check(p: u16) -> String {
    format!("HEALTHCHECK --interval=30s --timeout=5s --start-period=30s CMD [\"bash\", \"-c\", \"exec 3<>/dev/tcp/127.0.0.1/{p}\"]\n")
}

/// Folders a compiled program reads at run time.
pub fn data_folders(dir: &Path) -> String {
    ["templates", "static", "public", "views", "assets", "migrations", "config", "configs"].iter().filter(|f| dir.join(f).is_dir()).map(|f| format!("COPY {f} ./{f}\n")).collect()
}

pub fn compiled_dbs(text: &str) -> Vec<Db> {
    [(&["mongo-driver", "mongodb"][..], Db::Mongo), (&["lib/pq", "jackc/pgx", "gorm.io/driver/postgres", "\"postgres", "postgresql", "npgsql", "'pg'", "\"pg\"", "tokio-postgres"], Db::Postgres), (&["go-sql-driver/mysql", "gorm.io/driver/mysql", "\"mysql", "mysql-connector", "mysql2", "mysqlconnector", "pomelo"], Db::Mysql), (&["go-redis", "redigo", "data-redis", "stackexchange.redis", "'redis'", "\"redis\"", "\nredis"], Db::Redis)]
        .into_iter()
        .filter(|(names, _)| names.iter().any(|n| text.to_ascii_lowercase().contains(n)))
        .map(|(_, d)| d)
        .collect()
}

pub fn go(cx: &mut Ctx, dir: &Path) -> Service {
    let module = read(&dir.join("go.mod")).unwrap_or_default();
    let src = sources(dir, cx.others);
    let e = env(dir, &src);
    let wanted = module.lines().find_map(|l| l.trim().strip_prefix("go ")).map(|v| (v.trim().to_string(), "go.mod".to_string()));
    let v = cx.versions.pick(&ver::GO, wanted).cycle;
    // the folder with `func main`: the top one, else cmd/<name>
    let mut mains: Vec<&str> = src.iter().filter(|f| f.text.contains("package main") && f.text.contains("func main(")).map(|f| f.path.rsplit_once('/').map_or("", |(d, _)| d)).collect();
    mains.sort_by_key(|m| (m.matches('/').count(), m.len()));
    let main = mains.first().map_or(".".into(), |m| if m.is_empty() { ".".into() } else { format!("./{m}") });
    let p = listen_port(&e, &src, &["ListenAndServe(\"", ".Run(\"", ".Listen(\"", ".Start(\"", "PORT\", \"", "port = \"", "port := \"", "Addr:"], 8080);
    let what = [("gin-gonic/gin", "Go (Gin)"), ("gofiber/fiber", "Go (Fiber)"), ("labstack/echo", "Go (Echo)"), ("go-chi/chi", "Go (chi)")].iter().find(|(m, _)| module.contains(m)).map_or("Go", |(_, n)| n);
    let listens = src.iter().any(|f| ["net/http", "gin-gonic", "fiber", "echo", "grpc"].iter().any(|n| f.text.contains(n)));
    let mut s = Service::new(dir, what, listens.then_some(p));
    // these need C, so a small Linux with the usual C library
    let c = ["mattn/go-sqlite3", "confluent-kafka-go"].iter().any(|m| module.contains(m));
    let mut d = format!("# Build\nFROM golang:{v}{} AS build\nWORKDIR /src\nCOPY go.mod {}./\nRUN go mod download\nCOPY . .\nRUN CGO_ENABLED={} go build -trimpath -ldflags=\"-s -w\" -o /server {main}\n\n# Run\n", if c { "-trixie" } else { "" }, if exists(dir, "go.sum") { "go.sum " } else { "" }, c as u8);
    d += if c { "FROM debian:trixie-slim\nRUN apt-get update && apt-get install -y --no-install-recommends ca-certificates tzdata && rm -rf /var/lib/apt/lists/* && useradd app\n" } else { "FROM alpine:3\nRUN apk add --no-cache ca-certificates tzdata && adduser -D app\n" };
    d += &format!("WORKDIR /app\nCOPY --from=build /server /usr/local/bin/server\n{}USER app\n", data_folders(dir));
    if listens {
        d += &format!("EXPOSE {p}\n{}", if c { bash_check(p) } else { format!("HEALTHCHECK --interval=30s --timeout=5s CMD [\"nc\", \"-z\", \"127.0.0.1\", \"{p}\"]\n") });
        s.set.push(("PORT".into(), p.to_string()));
    }
    s.dockerfile = d + "CMD [\"server\"]\n";
    s.dbs = compiled_dbs(&module);
    s.env = e;
    hardcoded_note(&src, &mut s);
    s
}

/// `None`: a library or a test project.
pub fn dotnet(cx: &mut Ctx, dir: &Path) -> Option<Service> {
    let file = std::fs::read_dir(dir).ok()?.flatten().map(|f| f.path()).find(|p| p.extension().is_some_and(|e| e == "csproj" || e == "fsproj"))?;
    let text = read(&file)?;
    let web = text.contains("Microsoft.NET.Sdk.Web");
    let browser = text.contains("Microsoft.NET.Sdk.BlazorWebAssembly");
    if text.contains("Microsoft.NET.Test.Sdk") || !(web || browser || text.contains("<OutputType>Exe") || text.contains("Sdk.Worker")) {
        return None;
    }
    let target = value(&text, "TargetFramework").or_else(|| value(&read(&cx.root.join("Directory.Build.props")).unwrap_or_default(), "TargetFramework")).unwrap_or_default();
    let version = number(&target).filter(|v| v[0] >= 5).map(|v| (v[0].to_string(), file.file_name().unwrap_or_default().to_string_lossy().into_owned()));
    let pick = cx.versions.pick(&ver::DOTNET, version);
    let v = if pick.cycle.contains('.') { pick.cycle } else { format!("{}.0", pick.cycle) };
    let stem = file.file_stem()?.to_string_lossy().into_owned();
    let dll = value(&text, "AssemblyName").unwrap_or(stem);
    let mut s = Service::new(dir, if web { "ASP.NET Core" } else { ".NET" }, web.then_some(8080));
    s.whole_project = dir != cx.root && (text.contains("<ProjectReference") || exists(cx.root, "Directory.Build.props") || exists(cx.root, "Directory.Packages.props") || exists(cx.root, "global.json"));
    let base = if s.whole_project { cx.root } else { dir };
    let path = slashes(file.strip_prefix(base).unwrap_or(&file));
    // a program built for an older .NET runs on the newer one with this
    let roll = if pick.forced { "ENV DOTNET_ROLL_FORWARD=Major\n" } else { "" };
    s.dockerfile = format!("# Build\nFROM mcr.microsoft.com/dotnet/sdk:{v} AS build\nWORKDIR /src\nCOPY . .\nRUN dotnet publish \"{path}\" -c Release -o /out -p:UseAppHost=false\n\n# Run\nFROM mcr.microsoft.com/dotnet/{}:{v}\n{roll}WORKDIR /app\nCOPY --from=build /out .\nUSER $APP_UID\n{}ENTRYPOINT {}\n", if web { "aspnet" } else { "runtime" }, if web { format!("EXPOSE 8080\n{}", bash_check(8080)) } else { String::new() }, exec(&["dotnet", &format!("{dll}.dll")]));
    if browser {
        s.what = "Blazor WebAssembly".into();
        (s.port, s.host_port, s.is_static) = (Some(80), 8080, true);
        s.dockerfile = format!("# Build\nFROM mcr.microsoft.com/dotnet/sdk:{v} AS build\nWORKDIR /src\nCOPY . .\nRUN dotnet publish \"{path}\" -c Release -o /out\n\n{}", nginx(cx, "COPY --from=build /out/wwwroot /usr/share/nginx/html", true));
        s.ignore.extend(["**/bin", "**/obj"]);
        return Some(s);
    }
    let src = sources(dir, cx.others);
    s.env = env(dir, &src);
    s.dbs = compiled_dbs(&text);
    if !s.dbs.is_empty() {
        let name = json(&dir.join("appsettings.json"))["ConnectionStrings"].as_object().and_then(|o| o.keys().next().cloned()).unwrap_or("DefaultConnection".into());
        let pw = super::project::PASSWORD;
        if s.dbs.contains(&Db::Postgres) {
            s.set.push((format!("ConnectionStrings__{name}"), format!("Host=postgres;Database=app;Username=app;Password={pw}")));
        } else if s.dbs.contains(&Db::Mysql) {
            s.set.push((format!("ConnectionStrings__{name}"), format!("Server=mysql;Database=app;User=app;Password={pw}")));
        }
    }
    if web {
        s.set.push(("ASPNETCORE_HTTP_PORTS".into(), "8080".into()));
    }
    s.ignore.extend(["**/bin", "**/obj"]);
    Some(s)
}

pub fn ruby(cx: &mut Ctx, dir: &Path) -> Service {
    let gems = read(&dir.join("Gemfile")).unwrap_or_default();
    let src = sources(dir, cx.others);
    let mut e = env(dir, &src);
    let wanted = read(&dir.join(".ruby-version")).map(|t| (t.trim().trim_start_matches("ruby-").to_string(), ".ruby-version".to_string())).or_else(|| gems.lines().find_map(|l| l.trim().strip_prefix("ruby ")).and_then(quoted).map(|v| (v.to_string(), "Gemfile".into())));
    let v = cx.versions.pick(&ver::RUBY, wanted).cycle;
    let rails = exists(dir, "config/application.rb");
    let p = if rails { 3000 } else if exists(dir, "config.ru") { 9292 } else { 4567 };
    let web = rails || exists(dir, "config.ru") || ["sinatra", "roda", "hanami", "webrick", "puma"].iter().any(|g| gems.contains(g));
    let mut s = Service::new(dir, if rails { "Rails" } else { "Ruby" }, web.then_some(p));
    let port_text = p.to_string();
    let rails_start = format!("{}bundle exec rails db:prepare && exec bundle exec rails server -b 0.0.0.0 -p {p}", super::more::SECRET);
    let script = first(dir, &["app.rb", "main.rb", "server.rb", "bot.rb"]).unwrap_or("app.rb");
    let cmd = if rails { vec!["sh", "-c", &rails_start] } else if !web { vec!["bundle", "exec", "ruby", script] } else if exists(dir, "config.ru") { vec!["bundle", "exec", "rackup", "-o", "0.0.0.0", "-p", &port_text] } else { vec!["bundle", "exec", "ruby", script, "-o", "0.0.0.0", "-p", &port_text] };
    s.dbs = compiled_dbs(&gems.replace("gem \"", "gem '").replace('"', "'"));
    let libs = if s.dbs.contains(&Db::Postgres) { " libpq5" } else if s.dbs.contains(&Db::Mysql) { " libmariadb3" } else { "" };
    s.dockerfile = format!("# Gems\nFROM ruby:{v} AS build\nENV BUNDLE_WITHOUT=development:test\nWORKDIR /app\nCOPY Gemfile Gemfile.loc[k] ./\nRUN bundle install\nCOPY . .\n{}\n# Run\nFROM ruby:{v}-slim\nRUN apt-get update && apt-get install -y --no-install-recommends libyaml-0-2{libs} && rm -rf /var/lib/apt/lists/* && useradd --create-home app\nENV BUNDLE_WITHOUT=development:test{}\nWORKDIR /app\nCOPY --from=build /usr/local/bundle /usr/local/bundle\nCOPY --from=build --chown=app:app /app ./\nUSER app\n{}CMD {}\n", if rails && exists(dir, "app/assets") { "RUN SECRET_KEY_BASE_DUMMY=1 RAILS_ENV=production bundle exec rails assets:precompile\n" } else { "" }, if rails { " RAILS_ENV=production RAILS_LOG_TO_STDOUT=1 RAILS_SERVE_STATIC_FILES=1" } else { " APP_ENV=production RACK_ENV=production" }, if web { format!("EXPOSE {p}\n{}", bash_check(p)) } else { String::new() }, exec(&cmd));
    if let Some(db) = s.dbs.iter().find(|d| rails && matches!(d, Db::Postgres | Db::Mysql)).copied() {
        // Rails always lets this variable win over config/database.yml
        e.names.insert("DATABASE_URL".into());
        e.values.entry("DATABASE_URL".into()).or_insert(if db == Db::Mysql { "mysql2://localhost/" } else { "postgresql://localhost/" }.into());
        // new projects keep cache, jobs and websockets in databases of their own
        let config = read(&dir.join("config/database.yml")).unwrap_or_default();
        let production = after(&config, "\nproduction:").next().unwrap_or("");
        for name in ["cache", "queue", "cable"].into_iter().filter(|n| db == Db::Postgres && production.contains(&format!("\n  {n}:"))) {
            s.set.push((format!("{}_DATABASE_URL", name.to_uppercase()), format!("postgresql://app:{}@postgres:5432/{name}", super::project::PASSWORD)));
        }
    }
    if rails {
        s.notes.push("Rails: the tables are created at the start. For a server, put a fixed SECRET_KEY_BASE in .env (`rails secret` makes one), or people are logged out at every restart".into());
    }
    s.ignore.extend(["log/*", "tmp/*", "config/master.key"]);
    s.env = e;
    s
}
