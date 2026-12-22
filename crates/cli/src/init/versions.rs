//! Which version of a language or database an image gets: the one the project asks for, else the one installed on this
//! computer, else the newest long-term one; never one that is out of support. Support dates come from endoflife.date,
//! known vulnerabilities from osv.dev. Only a program's name and version number are sent, nothing about the project.
use serde_json::{json, Value};
use std::{
    collections::HashMap,
    process::{Command as Proc, Stdio},
};

pub struct Product {
    pub label: &'static str,
    /// its name at endoflife.date
    eol: &'static str,
    /// its name in OSV's Bitnami list; empty: OSV has no data on it
    osv: &'static str,
    /// prints the version installed on this computer
    probe: &'static [&'static str],
    /// prefer long-term releases
    lts: bool,
    /// newer versions run code written for older ones, so the newest is always right
    compatible: bool,
    /// (cycle, supported until), newest first: used without internet
    known: &'static [(&'static str, &'static str)],
}

const fn product(label: &'static str, eol: &'static str, osv: &'static str, probe: &'static [&'static str], known: &'static [(&'static str, &'static str)]) -> Product {
    Product { label, eol, osv, probe, lts: false, compatible: false, known }
}

pub static NODE: Product = Product { lts: true, ..product("Node.js", "nodejs", "node", &["node", "--version"], &[("26", "2029-04-30"), ("24", "2028-04-30"), ("22", "2027-04-30")]) };
pub static BUN: Product = Product { compatible: true, ..product("Bun", "bun", "", &["bun", "--version"], &[("1", "2099-01-01")]) };
pub static PHP: Product = product("PHP", "php", "php", &["php", "--version"], &[("8.5", "2029-12-31"), ("8.4", "2028-12-31"), ("8.3", "2027-12-31")]);
pub static PYTHON: Product = product("Python", "python", "python", &["python", "--version"], &[("3.14", "2030-10-31"), ("3.13", "2029-10-31"), ("3.12", "2028-10-31"), ("3.11", "2027-10-31")]);
pub static GO: Product = Product { compatible: true, ..product("Go", "go", "golang", &["go", "version"], &[("1.27", "2027-08-01"), ("1.26", "2027-02-01")]) };
pub static RUST: Product = Product { compatible: true, ..product("Rust", "rust", "", &["rustc", "--version"], &[("1", "2099-01-01")]) };
pub static JAVA: Product = Product { lts: true, ..product("Java", "eclipse-temurin", "java", &["java", "-version"], &[("25", "2033-09-30"), ("21", "2029-12-31"), ("17", "2027-10-31")]) };
pub static DOTNET: Product = Product { lts: true, ..product(".NET", "dotnet", "dotnet", &["dotnet", "--version"], &[("10", "2028-11-14")]) };
pub static RUBY: Product = product("Ruby", "ruby", "ruby", &["ruby", "--version"], &[("4.0", "2029-03-31"), ("3.4", "2028-03-31"), ("3.3", "2027-03-31")]);
pub static DENO: Product = Product { compatible: true, ..product("Deno", "deno", "deno", &["deno", "--version"], &[("2", "2099-01-01")]) };
pub static ELIXIR: Product = product("Elixir", "elixir", "elixir", &["elixir", "--short-version"], &[("1.19", "2099-01-01"), ("1.18", "2099-01-01")]);
pub static NGINX: Product = Product { lts: true, compatible: true, ..product("nginx", "nginx", "nginx", &[], &[("1.30", "2027-04-30")]) };
pub static MONGO: Product = product("MongoDB", "mongodb", "mongodb", &["mongod", "--version"], &[("8.0", "2029-10-31")]);
pub static MYSQL: Product = Product { lts: true, ..product("MySQL", "mysql", "", &["mysqld", "--version"], &[("9.7", "2034-04-30"), ("8.4", "2032-04-30")]) };
pub static POSTGRES: Product = product("PostgreSQL", "postgresql", "postgresql", &["postgres", "--version"], &[("18", "2030-11-14"), ("17", "2029-11-08"), ("16", "2028-11-09")]);
pub static REDIS: Product = product("Redis", "redis", "redis", &["redis-server", "--version"], &[("8.2", "2030-09-01")]);

type Version = Vec<u32>;

/// The first version number in `s`: `v22.3.0` -> [22, 3, 0], `Python 3.10.1` -> [3, 10, 1].
pub fn number(s: &str) -> Option<Version> {
    let start = s.find(|c: char| c.is_ascii_digit())?;
    let end = s[start..].find(|c: char| !c.is_ascii_digit() && c != '.').map_or(s.len(), |e| start + e);
    let v: Version = s[start..end].split('.').map_while(|p| p.parse().ok()).collect();
    (!v.is_empty()).then_some(v)
}

/// Does `v` satisfy a requirement as npm, Composer and pip write them (`>=18 <23`, `^8.2`, `~=3.11`, `20.x || 22`)?
/// A plain number means that line: `20` is any 20.x.
fn satisfies(v: &[u32], spec: &str) -> bool {
    spec.split('|').filter(|s| !s.trim().is_empty()).any(|alternative| {
        // `>= 18`: the operator belongs to the number after the space; ` - ` is npm's range
        let mut a = alternative.replace(',', " ");
        if let Some((from, to)) = alternative.split_once(" - ") {
            a = format!(">={} <={}", from.trim(), to.trim());
        }
        for op in ["=", ">", "<", "^", "~"] {
            while a.contains(&format!("{op} ")) {
                a = a.replace(&format!("{op} "), op);
            }
        }
        a.split_whitespace().all(|part| {
            let digits = part.find(|c: char| c.is_ascii_digit()).unwrap_or(part.len());
            let (op, Some(want)) = (part[..digits].trim_end_matches('v'), number(part)) else { return true }; // `*`
            let at = |i: usize| v.get(i).copied().unwrap_or(0);
            let ge = (0..want.len()).map(at).collect::<Vec<_>>() >= want;
            let same = |n: usize| (0..n.min(want.len())).all(|i| at(i) == want[i]);
            match op {
                ">=" => ge,
                ">" => ge && !same(want.len()),
                "<" => !ge,
                "<=" => !ge || same(want.len()),
                "!=" => !same(want.len()),
                "^" => ge && same(1),
                // Ruby and Elixir: `~> 1.15` allows every later 1.x, `~> 1.15.2` only 1.15.x
                "~>" => ge && same(if want.len() < 3 { 1 } else { 2 }),
                // `~8.2` in Composer and `~=3.11` in pip allow 8.3 and 3.12, npm's `~8.2` does not: take the narrow one
                "~" | "~=" => ge && same(2),
                _ => same(want.len()),
            }
        })
    })
}

#[derive(Clone, Debug)]
struct Cycle {
    name: String,
    released: String,
    until: String,
    lts: bool,
    latest: String,
}

/// The answer: what goes into the image tag, and the sentences that explain it.
#[derive(Clone, Debug)]
pub struct Pick {
    pub cycle: String,
    /// with every number: 2.9.9
    pub latest: String,
    /// The project asks for a version that is no longer supported, so it gets a newer one than it allows.
    pub forced: bool,
}

pub struct Versions {
    offline: bool,
    /// 2026-12-22
    today: String,
    picks: HashMap<String, Pick>,
    /// one line per decision, for the summary
    pub report: Vec<String>,
    probe: fn(&[&str]) -> Option<String>,
}

fn curl(args: &[&str]) -> Option<Value> {
    let out = Proc::new("curl").args(["-fsSL", "--max-time", "10"]).args(args).stdin(Stdio::null()).stderr(Stdio::null()).output().ok()?;
    out.status.success().then(|| serde_json::from_slice(&out.stdout).ok())?
}

/// What `node --version` and friends print (`java` uses stderr).
fn run_probe(argv: &[&str]) -> Option<String> {
    let out = Proc::new(argv.first()?).args(&argv[1..]).stdin(Stdio::null()).output().ok()?;
    let text = [out.stdout, out.stderr].concat();
    out.status.success().then(|| String::from_utf8_lossy(&text).into_owned())
}

/// `date` (yyyy-mm-dd) moved by about `days`: the day of the month is good enough to compare support dates.
fn shift(date: &str, days: i64) -> String {
    let n: Vec<i64> = date.split('-').filter_map(|p| p.parse().ok()).collect();
    let [y, m, d] = n[..] else { return date.into() };
    let total = y * 12 * 30 + (m - 1) * 30 + (d - 1).min(29) + days * 360 / 365;
    format!("{:04}-{:02}-{:02}", total / 360, total % 360 / 30 + 1, total % 30 + 1)
}

impl Versions {
    pub fn new(offline: bool) -> Versions {
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
        Versions { offline, today: crate::api::rfc3339(now)[..10].into(), picks: HashMap::new(), report: vec![], probe: run_probe }
    }

    /// No internet, nothing installed, a fixed day.
    #[cfg(test)]
    pub fn for_tests() -> Versions {
        Versions { offline: true, today: "2026-12-22".into(), probe: |_| None, ..Versions::new(true) }
    }

    /// The version this computer has, as printed numbers.
    pub fn installed(&self, p: &Product) -> Option<String> {
        if p.probe.is_empty() {
            return None;
        }
        let v = number(&(self.probe)(p.probe)?)?;
        // Java 8 calls itself 1.8
        let v = if p.eol == "eclipse-temurin" && v[0] == 1 { v[1..].to_vec() } else { v };
        Some(v.iter().map(u32::to_string).collect::<Vec<_>>().join("."))
    }

    /// Major version of another program on this computer (`pnpm`).
    pub fn installed_program(&self, name: &str) -> Option<u32> {
        // npm's programs are .cmd files on Windows, which only cmd can start
        let argv: &[&str] = if cfg!(windows) { &["cmd", "/c", name, "--version"] } else { &[name, "--version"] };
        number(&(self.probe)(argv)?).map(|v| v[0])
    }

    fn cycles(&mut self, p: &Product) -> Vec<Cycle> {
        if !self.offline {
            match curl(&[&format!("https://endoflife.date/api/{}.json", p.eol)]) {
                Some(Value::Array(list)) => return list.iter().map(|c| self.cycle(p, c)).collect(),
                // say it once, and do not wait for the network again
                _ => {
                    self.offline = true;
                    self.report.push("! No internet (or endoflife.date is down): versions come from a built-in list and were not checked for vulnerabilities".into());
                }
            }
        }
        p.known.iter().map(|(name, until)| Cycle { name: name.to_string(), released: "2000-01-01".into(), until: until.to_string(), lts: p.lts, latest: name.to_string() }).collect()
    }

    fn cycle(&self, p: &Product, c: &Value) -> Cycle {
        let s = |k: &str| c[k].as_str().unwrap_or("").to_string();
        let name = s("cycle");
        let lts = match &c["lts"] {
            Value::Bool(b) => *b,
            Value::String(since) => *since <= self.today,
            _ => false,
        } || (p.eol == "nginx" && number(&name).is_some_and(|v| v.get(1).is_some_and(|m| m % 2 == 0))); // even: the stable line
        let until = match &c["eol"] {
            Value::Bool(true) => "0000-00-00".into(),
            Value::String(d) => d.clone(),
            _ => "9999-12-31".into(),
        };
        Cycle { released: s("releaseDate"), latest: s("latest"), name, until, lts }
    }

    /// Ids of the vulnerabilities OSV lists for this exact version; `None`: could not be checked.
    fn vulnerabilities(&self, p: &Product, version: &str) -> Option<Vec<String>> {
        if self.offline || p.osv.is_empty() {
            return None;
        }
        // their numbers have three parts: 18.7 -> 18.7.0, 25.0.5.1+2 -> 25.0.5
        let mut v = number(version)?;
        v.resize(3, 0);
        let q = json!({"version": format!("{}.{}.{}", v[0], v[1], v[2]), "package": {"ecosystem": "Bitnami", "name": p.osv}});
        let r = curl(&["-H", "Content-Type: application/json", "-d", &q.to_string(), "https://api.osv.dev/v1/query"])?;
        Some(r["vulns"].as_array().map(|l| l.iter().filter_map(|x| x["id"].as_str().map(|i| i.replacen("BIT-", "", 1))).collect()).unwrap_or_default())
    }

    /// Decide. `wanted` is (requirement, the file it comes from).
    pub fn pick(&mut self, p: &'static Product, wanted: Option<(String, String)>) -> Pick {
        let wanted = wanted.filter(|(s, _)| number(s).is_some()); // `lts/*`, `node`, `*`: no wish at all
        let key = format!("{} {}", p.eol, wanted.as_ref().map_or("", |w| &w.0));
        if let Some(done) = self.picks.get(&key) {
            return done.clone();
        }
        let all = self.cycles(p);
        let mine = self.installed(p);
        let (chosen, why, forced) = choose(p, &all, &self.today, wanted.as_ref(), mine.as_deref());
        let mut chosen = chosen.clone();
        let mut found = self.vulnerabilities(p, &chosen.latest);
        // a newer line the project also allows, with fewer open holes, is the better one (the closest, if several are equal)
        if let Some(open) = found.as_ref().map(Vec::len).filter(|n| *n > 0) {
            let allowed = |c: &Cycle| wanted.as_ref().is_none_or(|w| forced || satisfies(&number(&c.latest).unwrap_or_default(), &w.0));
            let mut others: Vec<Cycle> = all.iter().filter(|c| usable(c, &self.today) && number(&c.name) > number(&chosen.name) && settled(p, c, &self.today) && allowed(c)).cloned().collect();
            others.sort_by_key(|c| number(&c.name));
            let best = others.into_iter().filter_map(|c| self.vulnerabilities(p, &c.latest).map(|f| (c, f))).min_by_key(|(_, f)| f.len()).filter(|(_, f)| f.len() < open);
            if let Some((c, f)) = best {
                self.report.push(format!("! {} {} has {open} open vulnerabilities, {} has {}: using that", p.label, chosen.latest, c.latest, f.len()));
                (chosen, found) = (c, Some(f));
            }
        }
        let until = if chosen.until.starts_with("9999") || chosen.until.starts_with("2099") { "supported".into() } else { format!("supported until {}", chosen.until) };
        let safe = match &found {
            None => "vulnerabilities not checked".into(),
            Some(f) if f.is_empty() => "no known vulnerabilities".into(),
            Some(f) => format!("{} listed as open: {}", f.len(), f.iter().take(3).cloned().collect::<Vec<_>>().join(", ")),
        };
        self.report.push(format!("{} {} ({why}): {until}, {safe}", p.label, chosen.latest));
        if chosen.until < shift(&self.today, 180) {
            self.report.push(format!("! {} {} loses support on {}: plan the move to a newer one", p.label, chosen.name, chosen.until));
        }
        // the computer's own copy, when it is the one that is behind
        if let Some(m) = mine.filter(|m| number(m) != number(&chosen.latest))
            && let Some(f) = self.vulnerabilities(p, &m).filter(|f| !f.is_empty())
        {
            self.report.push(format!("! {} {m} on this computer has {} known vulnerabilities: update it. The image does not use it", p.label, f.len()));
        }
        let pick = Pick { cycle: chosen.name, latest: chosen.latest, forced };
        self.picks.insert(key, pick.clone());
        pick
    }
}

fn usable(c: &Cycle, today: &str) -> bool {
    c.released.as_str() <= today && c.until.as_str() > today
}

/// Not brand new: libraries and base images need some months to follow a new version.
fn settled(p: &Product, c: &Cycle, today: &str) -> bool {
    if p.lts { c.lts } else { p.compatible || c.released <= shift(today, -365) }
}

fn choose<'a>(p: &Product, all: &'a [Cycle], today: &str, wanted: Option<&(String, String)>, mine: Option<&str>) -> (&'a Cycle, String, bool) {
    // newest first, whatever order the list came in
    let mut live: Vec<&Cycle> = all.iter().filter(|c| usable(c, today)).collect();
    live.sort_by_key(|c| std::cmp::Reverse(number(&c.name)));
    let fallback = || live.first().copied().or(all.first()).expect("every product has a version");
    let best = |list: &[&'a Cycle]| list.iter().find(|c| settled(p, c, today)).or(list.first()).copied();
    // the line a version belongs to: 22.3.0 -> 22, 8.2.1 -> 8.2
    let line = |v: &str| live.iter().find(|c| number(&c.name).is_some_and(|n| satisfies(&number(v).unwrap_or_default(), &n.iter().map(u32::to_string).collect::<Vec<_>>().join(".")))).copied();
    // the closest supported version above one that is gone, with at least half a year left
    let after = |v: &str| {
        let above: Vec<&Cycle> = live.iter().filter(|c| number(&c.name) > number(v)).copied().collect();
        above.iter().rev().find(|c| settled(p, c, today) && c.until > shift(today, 180)).copied().or_else(|| best(&above))
    };
    if let Some((spec, file)) = wanted {
        let ok: Vec<&Cycle> = live.iter().filter(|c| satisfies(&number(&c.latest).unwrap_or_default(), spec) || satisfies(&number(&c.name).unwrap_or_default(), spec)).copied().collect();
        if p.compatible && !live.is_empty() {
            return (best(&live).unwrap_or_else(fallback), format!("newest; {file} asks for {spec}"), false);
        }
        if let Some(c) = mine.and_then(line).filter(|c| ok.iter().any(|o| o.name == c.name)) {
            return (c, format!("this computer has {}, {file} allows it", mine.unwrap_or("")), false);
        }
        if let Some(c) = best(&ok) {
            return (c, format!("{file} asks for {spec}"), false);
        }
        // an exact patch (20.11.1) of a live line: the same line with its fixes
        if let Some(c) = line(spec) {
            return (c, format!("{file} asks for {spec}, this is that line with its security fixes"), false);
        }
        let c = after(spec).unwrap_or_else(fallback);
        return (c, format!("{file} asks for {spec}, which is no longer supported"), true);
    }
    if let Some(m) = mine.filter(|_| !p.compatible) {
        return match line(m) {
            Some(c) if c.until > shift(today, 90) => (c, format!("this computer has {m}"), false),
            _ => (after(m).unwrap_or_else(fallback), format!("this computer has {m}, which is no longer supported or about to be"), false),
        };
    }
    (best(&live).unwrap_or_else(fallback), if p.lts { "newest long-term version".into() } else { "newest settled version".into() }, false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn requirements_as_npm_composer_and_pip_write_them() {
        let ok = |v: &str, s: &str| satisfies(&number(v).unwrap(), s);
        assert!(ok("22.3.0", ">=18") && ok("22.3.0", ">= 18 <23") && ok("22.3.0", "18 || 22") && ok("22.3.0", "22.x") && ok("22.3.0", "v22"));
        assert!(!ok("22.3.0", "^18.0.0") && !ok("22.3.0", "<22") && !ok("22.3.0", "20") && !ok("17.9.0", ">=18"));
        assert!(ok("8.4.29", "^8.2") && !ok("8.1.0", "^8.2") && ok("3.12.1", ">=3.10,<3.13") && !ok("3.13.0", ">=3.10,<3.13"));
        assert!(ok("20.1.0", "18 - 20") && !ok("21.0.0", "18 - 20") && ok("18.1.0", "<=18") && !ok("18.1.0", ">18") && ok("5.0.0", "*"));
        assert!(ok("1.20.5", "~> 1.15") && !ok("1.20.5", "~> 1.15.2") && ok("3.4.1", "~> 3.3") && !ok("2.0.0", "~> 1.15"));
        assert!(!ok("2.0.0", "1"), "a plain number is a line, not a minimum");
    }

    fn cycles() -> Vec<Cycle> {
        let c = |n: &str, r: &str, u: &str, lts| Cycle { name: n.into(), released: r.into(), until: u.into(), lts, latest: format!("{n}.9.1") };
        vec![c("27", "2026-10-15", "2029-01-01", false), c("26", "2026-05-05", "2029-04-30", true), c("24", "2025-05-06", "2028-04-30", true), c("22", "2024-04-24", "2027-04-30", true), c("18", "2022-04-19", "2025-04-30", true)]
    }

    #[test]
    fn project_then_computer_then_long_term_and_never_an_unsupported_one() {
        let all = cycles();
        let go = |w: Option<&str>, m: Option<&str>| {
            let w = w.map(|s| (s.to_string(), "package.json".to_string()));
            let (c, _, forced) = choose(&NODE, &all, "2026-12-22", w.as_ref(), m);
            (c.name.clone(), forced)
        };
        assert_eq!(go(None, None), ("26".into(), false)); // newest LTS, not the newer 27
        assert_eq!(go(None, Some("22.3.0")), ("22".into(), false));
        assert_eq!(go(None, Some("18.2.0")), ("24".into(), false)); // 22 has under half a year left
        assert_eq!(go(Some(">=20"), Some("22.3.0")), ("22".into(), false));
        assert_eq!(go(Some("24"), Some("22.3.0")), ("24".into(), false)); // the project wins over the computer
        assert_eq!(go(Some("24.1.0"), None), ("24".into(), false)); // an exact patch gets the fixed one
        assert_eq!(go(Some("^18.0.0"), Some("22.3.0")), ("24".into(), true));
    }

    #[test]
    fn dates_move() {
        assert_eq!(shift("2026-12-22", 0), "2026-12-22");
        assert!(shift("2026-12-22", 180).starts_with("2027-06") && shift("2026-12-22", -365).starts_with("2025-12"));
    }
}
