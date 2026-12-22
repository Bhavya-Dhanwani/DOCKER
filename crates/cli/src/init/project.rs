//! Reading a project: which folders hold a program, their source text, and what that text says about ports,
//! environment variables and databases.
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Path, PathBuf},
};

/// Never looked into: dependencies, build output, editor files. (Anything starting with a dot is skipped too.)
const SKIP: [&str; 25] = [
    "node_modules", "vendor", "venv", "env", "target", "dist", "build", "out", "bin", "obj", "coverage", "__pycache__", "site-packages", "bower_components", "test", "tests", "__tests__", "spec", "e2e", "docs", "examples",
    "fixtures", "storage", "uploads", "supabase",
];
/// Files whose text is read for hints.
const SOURCE: [&str; 34] = ["js", "mjs", "cjs", "ts", "mts", "cts", "jsx", "tsx", "vue", "svelte", "php", "py", "go", "rs", "java", "kt", "cs", "rb", "properties", "yml", "yaml", "prisma", "scala", "ex", "exs", "dart", "swift", "c", "cc", "cpp", "cxx", "h", "hpp", "conf"];

pub struct File {
    /// relative to the service's folder, with `/`
    pub path: String,
    pub text: String,
}

/// A text file whatever Windows wrote it as: PowerShell 5's `pip freeze > requirements.txt` makes UTF-16.
pub fn read(p: &Path) -> Option<String> {
    let b = fs::read(p).ok()?;
    Some(match b.as_slice() {
        [0xFF, 0xFE, rest @ ..] => String::from_utf16_lossy(&rest.as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).collect::<Vec<_>>()),
        [0xEF, 0xBB, 0xBF, rest @ ..] => String::from_utf8_lossy(rest).into_owned(),
        b => String::from_utf8_lossy(b).into_owned(),
    })
}

fn names(dir: &Path) -> Vec<(String, PathBuf, bool)> {
    // no links: a loop would never end, and what they point to may lie outside the project
    let mut v: Vec<_> = fs::read_dir(dir).into_iter().flatten().flatten().filter_map(|e| { let t = e.file_type().ok()?; (!t.is_symlink()).then(|| (e.file_name().to_string_lossy().into_owned(), e.path(), t.is_dir())) }).collect();
    v.sort();
    v
}

/// The project's folders, outermost first, down to four levels.
pub fn folders(root: &Path) -> Vec<PathBuf> {
    let mut all = vec![root.to_path_buf()];
    let mut level = all.clone();
    for _ in 0..4 {
        level = level.iter().flat_map(|d| names(d)).filter(|(n, _, dir)| *dir && !n.starts_with('.') && !SKIP.contains(&n.to_ascii_lowercase().as_str())).map(|(_, p, _)| p).collect();
        all.extend(level.iter().cloned());
    }
    all
}

/// The source files under `dir`, without the folders of other services.
/// ponytail: stops at 600 files or 6 MB; ports and variables nearly always show up long before that
pub fn sources(dir: &Path, others: &[PathBuf]) -> Vec<File> {
    let (mut out, mut todo, mut size) = (vec![], vec![dir.to_path_buf()], 0);
    while let Some(d) = todo.pop() {
        for (name, path, is_dir) in names(&d) {
            if is_dir {
                if !name.starts_with('.') && !SKIP.contains(&name.to_ascii_lowercase().as_str()) && !others.contains(&path) {
                    todo.insert(0, path); // breadth first: the entry files come before the deep ones
                }
            } else if path.extension().is_some_and(|e| SOURCE.iter().any(|s| e.eq_ignore_ascii_case(s))) && fs::metadata(&path).is_ok_and(|m| m.len() < 400_000) {
                let Some(text) = read(&path) else { continue };
                size += text.len();
                out.push(File { path: slashes(path.strip_prefix(dir).unwrap_or(&path)), text });
                if out.len() >= 600 || size > 6_000_000 {
                    return out;
                }
            }
        }
    }
    out
}

pub fn slashes(p: &Path) -> String {
    p.to_string_lossy().replace('\\', "/")
}

/// What follows each `pat` in `text`.
pub fn after<'a>(text: &'a str, pat: &'a str) -> impl Iterator<Item = &'a str> {
    text.match_indices(pat).map(move |(i, _)| &text[i + pat.len()..])
}

/// The identifier `s` starts with.
pub fn ident(s: &str) -> &str {
    &s[..s.find(|c: char| !c.is_ascii_alphanumeric() && c != '_').unwrap_or(s.len())]
}

/// The text of the quoted string `s` starts with (after blanks).
pub fn quoted(s: &str) -> Option<&str> {
    let s = s.trim_start();
    let q = s.chars().next().filter(|c| "'\"`".contains(*c))?;
    s[1..].split_once(q).map(|(v, _)| v)
}

/// A port at the start of `s`, after blanks, quotes and the like: ` || "5000"` -> 5000.
pub fn port(s: &str) -> Option<u16> {
    let s = s.trim_start_matches([' ', '|', '?', '"', '\'', '`', ')', ',', '(', ':', '=']);
    let n = &s[..s.find(|c: char| !c.is_ascii_digit()).unwrap_or(s.len())];
    n.parse().ok().filter(|p| *p >= 80)
}

/// `KEY = "value"` / `key: value` / `<key>value</key>` in TOML, properties, YAML or XML, first match.
/// ponytail: line by line, sections ignored; a TOML parser if two sections ever disagree on a key we read
pub fn value(text: &str, key: &str) -> Option<String> {
    if let Some(v) = after(text, &format!("<{key}>")).next() {
        return v.split('<').next().map(|v| v.trim().to_string());
    }
    text.lines().find_map(|l| {
        let rest = l.trim().strip_prefix(key)?.trim_start();
        let v = rest.strip_prefix('=').or_else(|| rest.strip_prefix(':'))?.trim();
        let v = quoted(v).unwrap_or_else(|| v.split(" #").next().unwrap_or(v).trim());
        (!v.is_empty()).then(|| v.to_string())
    })
}

/// The environment variables a service uses: what its `.env` files set, and the names its code reads.
#[derive(Default)]
pub struct Env {
    pub values: BTreeMap<String, String>,
    pub names: BTreeSet<String>,
    /// the `.env` file itself is there (not only an example)
    pub file: bool,
}

pub fn env(dir: &Path, src: &[File]) -> Env {
    let mut e = Env { file: dir.join(".env").is_file(), ..Env::default() };
    for f in [".env", ".env.local", ".env.production", ".env.development", ".env.example", ".env.sample"] {
        for kv in read(&dir.join(f)).map(|t| docker_core::env::parse_env_file(&t)).unwrap_or_default() {
            if let Some((k, v)) = kv.split_once('=') {
                e.names.insert(k.into());
                e.values.entry(k.into()).or_insert_with(|| v.into()); // the real file comes first
            }
        }
    }
    for f in src {
        // const { DB_HOST: host, DB_USER = "x" } = process.env
        for part in f.text.split("} = process.env").collect::<Vec<_>>().split_last().map_or(&[][..], |(_, before)| before) {
            let inner = part.rsplit('{').next().unwrap_or("");
            e.names.extend(inner.split([',', '\n']).map(|n| ident(n.trim())).filter(|n| n.len() > 1 && !n.chars().any(|c| c.is_ascii_lowercase())).map(String::from));
        }
        for pat in ["process.env.", "import.meta.env.", "Bun.env.", "$_ENV['", "$_ENV[\"", "$_SERVER['", "process.env['", "process.env[\"", "os.environ['", "os.environ[\"", "os.environ.get('", "os.environ.get(\"", "environ.get('", "environ.get(\"", "getenv('", "getenv(\"", "Getenv(\"", "LookupEnv(\"", "env::var(\"", "env('", "env(\"", "config('", "config(\"", "GetEnvironmentVariable(\"", "get_env(\"", "fetch_env!(\"", "Deno.env.get(\"", "Platform.environment['", "Environment.get(\"", "ENV['", "ENV[\"", "ENV.fetch('", "ENV.fetch(\""] {
            e.names.extend(after(&f.text, pat).map(ident).filter(|n| n.len() > 1 && !n.chars().any(|c| c.is_ascii_lowercase())).map(String::from));
        }
    }
    e
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, PartialOrd, Ord)]
pub enum Db {
    Mongo,
    Postgres,
    Mysql,
    Redis,
}

impl Db {
    pub fn service(self) -> &'static str {
        match self {
            Db::Mongo => "mongo",
            Db::Postgres => "postgres",
            Db::Mysql => "mysql",
            Db::Redis => "redis",
        }
    }

    pub fn port(self) -> u16 {
        match self {
            Db::Mongo => 27017,
            Db::Postgres => 5432,
            Db::Mysql => 3306,
            Db::Redis => 6379,
        }
    }

    fn schemes(self) -> &'static [&'static str] {
        match self {
            Db::Mongo => &["mongodb://", "mongodb+srv://"],
            Db::Postgres => &["postgres://", "postgresql://", "postgresql+psycopg2://", "postgresql+psycopg://", "postgresql+asyncpg://", "jdbc:postgresql://"],
            Db::Mysql => &["mysql://", "mysql+pymysql://", "mysql+mysqlconnector://", "mysql2://", "mariadb://", "jdbc:mysql://"],
            Db::Redis => &["redis://", "rediss://"],
        }
    }

    /// Words that start this database's variable names.
    fn prefixes(self) -> &'static [&'static str] {
        match self {
            Db::Mongo => &["MONGO", "DATABASE", "DB"],
            Db::Postgres => &["POSTGRES", "PG", "DATABASE", "DB", "SQL"],
            Db::Mysql => &["MYSQL", "MARIADB", "DATABASE", "DB", "SQL"],
            Db::Redis => &["REDIS"],
        }
    }
}

/// Password of the compose databases. They are only reachable from the other containers.
pub const PASSWORD: &str = "${COMPOSE_DB_PASSWORD:-app}";

pub enum Link {
    /// The project's settings already point to a server elsewhere (Atlas, RDS, ...): nothing to add.
    Remote(String),
    /// Variables that point the program to the compose database, and its database name.
    Local(Vec<(String, String)>, String),
}

fn is_local(host: &str) -> bool {
    let h = host.to_ascii_lowercase();
    h.is_empty() || ["localhost", "127.0.0.1", "0.0.0.0", "::1", "[::1]", "host.docker.internal", "mongo", "mongodb", "postgres", "mysql", "db", "database", "redis", "mariadb"].contains(&h.as_str())
}

/// `scheme://user:pass@host:port/name?x` -> (scheme, host, name)
fn split_url(v: &str) -> Option<(&str, &str, &str)> {
    let (scheme, rest) = v.split_once("://")?;
    let rest = rest.split('?').next()?;
    let (authority, name) = rest.split_once('/').unwrap_or((rest, ""));
    let host = authority.rsplit('@').next()?.split(',').next()?;
    let host = if host.starts_with('[') { host } else { host.split(':').next()? };
    Some((scheme, host, name))
}

/// Connect the program to `db`: find the variables it reads and what they must say inside compose.
pub fn link(db: Db, env: &Env, project: &str) -> Link {
    let mut set: Vec<(String, String)> = vec![];
    let mut name = String::new();
    let (mut urls, mut parts) = (vec![], vec![]);
    for n in &env.names {
        let up = n.to_ascii_uppercase();
        let v = env.values.get(n).map(String::as_str).unwrap_or("");
        let typed = db.schemes().iter().any(|s| v.starts_with(s));
        // a value for another kind of database: not ours (DATABASE_URL of the Postgres next to a Redis)
        if v.contains("://") && !typed {
            continue;
        }
        let Some(rest) = db.prefixes().iter().find_map(|p| up.strip_prefix(p)) else {
            if typed {
                urls.push((n, v));
            }
            continue;
        };
        let tail = rest.rsplit('_').next().unwrap_or("");
        match tail {
            _ if typed => urls.push((n, v)),
            "URL" | "URI" | "DSN" | "STRING" => urls.push((n, v)),
            // Laravel's DB_CONNECTION=mysql is a driver name, MONGO_CONNECTION an address
            "CONNECTION" | "CONN" if matches!(db, Db::Mongo | Db::Redis) => urls.push((n, v)),
            _ if ["MONGO", "MONGODB", "REDIS"].contains(&up.as_str()) => urls.push((n, v)),
            _ => parts.push((n, tail.to_string(), v)),
        }
    }
    for (_, v) in &urls {
        if let Some((_, host, db_name)) = split_url(v) {
            if v.starts_with("mongodb+srv") || !is_local(host) {
                return Link::Remote(host.into());
            }
            name = if db_name.is_empty() { name } else { db_name.into() };
        }
    }
    if let Some((_, _, v)) = parts.iter().find(|(_, t, v)| matches!(t.as_str(), "HOST" | "HOSTNAME" | "SERVER") && !is_local(v)) {
        return Link::Remote(v.to_string());
    }
    if let Some((_, _, v)) = parts.iter().find(|(n, t, v)| !v.is_empty() && (matches!(t.as_str(), "NAME" | "DATABASE" | "DB" | "DBNAME") || (t.is_empty() && n.as_str() == "DATABASE"))) {
        name = v.to_string();
    }
    let clean: String = name.chars().filter(|c| c.is_ascii_alphanumeric() || "_-".contains(*c)).collect();
    // a database name without quoting anywhere: letters, digits and _
    let name = if clean.is_empty() { project.chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '_' }).collect() } else { clean };
    let host = db.service();
    let address = |v: &str| {
        let scheme = split_url(v).map(|(s, _, _)| s);
        match db {
            Db::Mongo => format!("mongodb://{host}:27017/{name}"),
            Db::Redis => format!("redis://{host}:6379"),
            // jdbc URLs carry no login; Spring has variables of its own for that
            _ if scheme.is_some_and(|s| s.starts_with("jdbc:")) => format!("{}://{host}:{}/{name}", scheme.unwrap_or_default(), db.port()),
            _ => {
                let tail = v.split_once('?').map(|(_, q)| format!("?{q}")).unwrap_or_default();
                format!("{}://app:{PASSWORD}@{host}:{}/{name}{}", scheme.unwrap_or(if db == Db::Mysql { "mysql" } else { "postgresql" }), db.port(), tail.replace('$', "$$"))
            }
        }
    };
    for (n, v) in &urls {
        set.push((n.to_string(), address(v)));
    }
    for (n, tail, _) in &parts {
        let v = match tail.as_str() {
            "HOST" | "HOSTNAME" | "SERVER" => host.to_string(),
            "PORT" => db.port().to_string(),
            // Mongo and Redis run without a login inside compose: a password left over from .env would be refused
            "PASS" | "PASSWORD" | "PWD" if matches!(db, Db::Redis | Db::Mongo) => String::new(),
            "USER" | "USERNAME" if matches!(db, Db::Postgres | Db::Mysql) => "app".into(),
            "PASS" | "PASSWORD" | "PWD" => PASSWORD.into(),
            "NAME" | "DATABASE" | "DB" | "DBNAME" if db != Db::Redis => name.clone(),
            _ => continue,
        };
        set.push((n.to_string(), v));
    }
    Link::Local(set, name)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn local(db: Db, kv: &[(&str, &str)]) -> (Vec<(String, String)>, String) {
        let mut e = Env::default();
        for (k, v) in kv {
            e.names.insert(k.to_string());
            e.values.insert(k.to_string(), v.to_string());
        }
        match link(db, &e, "my-shop") {
            Link::Local(v, n) => (v, n),
            Link::Remote(h) => panic!("remote {h}"),
        }
    }

    #[test]
    fn database_variables_point_to_the_compose_service() {
        let (v, n) = local(Db::Mongo, &[("MONGO_URI", "mongodb://127.0.0.1:27017/shop?x=1"), ("PORT", "5000"), ("REDIS_URL", "redis://localhost:6379")]);
        assert_eq!((v, n.as_str()), (vec![("MONGO_URI".to_string(), "mongodb://mongo:27017/shop".to_string())], "shop"));
        let (v, n) = local(Db::Mysql, &[("DB_CONNECTION", "mysql"), ("DB_HOST", "127.0.0.1"), ("DB_DATABASE", "laravel"), ("DB_USERNAME", "root"), ("DB_PASSWORD", "")]);
        assert_eq!(n, "laravel");
        assert!(v.contains(&("DB_HOST".into(), "mysql".into())) && v.contains(&("DB_USERNAME".into(), "app".into())) && v.contains(&("DB_PASSWORD".into(), PASSWORD.into())));
        assert!(!v.iter().any(|(k, _)| k == "DB_CONNECTION"), "{v:?}");
        let (v, n) = local(Db::Postgres, &[("DATABASE_URL", "")]);
        assert_eq!((v[0].1.as_str(), n.as_str()), ("postgresql://app:${COMPOSE_DB_PASSWORD:-app}@postgres:5432/my_shop", "my_shop"));
    }

    #[test]
    fn a_database_elsewhere_is_left_alone() {
        for (db, k, v) in [(Db::Mongo, "MONGO_URI", "mongodb+srv://u:p@cluster0.x.mongodb.net/shop"), (Db::Postgres, "DATABASE_URL", "postgres://u:p@db.example.com:5432/x"), (Db::Mysql, "DB_HOST", "x.rds.amazonaws.com")] {
            let mut e = Env::default();
            e.names.insert(k.into());
            e.values.insert(k.into(), v.into());
            assert!(matches!(link(db, &e, "p"), Link::Remote(_)), "{v}");
        }
    }

    #[test]
    fn small_readers() {
        assert_eq!(port(" || '5000')"), Some(5000));
        assert_eq!(port("PORT, () =>"), None);
        assert_eq!(value("<java.version>21</java.version>", "java.version").as_deref(), Some("21"));
        assert_eq!(value("[project]\nrequires-python = \">=3.11\"\n", "requires-python").as_deref(), Some(">=3.11"));
        assert_eq!(value("server.port=9090\n", "server.port").as_deref(), Some("9090"));
        assert_eq!(quoted(" '/api': {"), Some("/api"));
    }
}

/// `dir` is a member of an npm, yarn or pnpm workspace further up: that top folder, which has the lock file.
pub fn workspace_top(dir: &Path) -> Option<PathBuf> {
    let locks = ["package-lock.json", "yarn.lock", "pnpm-lock.yaml", "bun.lock", "bun.lockb"];
    if !dir.join("package.json").is_file() || dir.join(".git").exists() || locks.iter().any(|l| dir.join(l).is_file()) {
        return None;
    }
    let top = dir.ancestors().skip(1).take(4).find(|up| up.join("pnpm-workspace.yaml").is_file() || read(&up.join("package.json")).is_some_and(|t| t.contains("\"workspaces\"")))?;
    Some(top.into())
}
