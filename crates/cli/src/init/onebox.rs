//! One image for a frontend and its Node.js server: the built pages go into the folder the server hands out.
use super::{
    project::{after, ident, quoted, slashes, sources, File},
    stacks::Service,
};
use std::path::Path;

/// What a server's code says about the pages it hands out.
#[derive(Default)]
pub struct Pages {
    /// folders inside the image
    pub dirs: Vec<String>,
    /// unknown addresses get index.html
    pub fallback: bool,
}

/// `/app/src` + `../public` -> `/app/public`
fn join(base: &str, parts: &[&str]) -> Option<String> {
    let mut out: Vec<&str> = vec![];
    for p in base.split('/').chain(parts.iter().flat_map(|p| p.split('/'))) {
        match p {
            "" | "." => {}
            ".." => drop(out.pop()?),
            p => out.push(p),
        }
    }
    Some(format!("/{}", out.join("/")))
}

/// Up to the bracket that closes the call.
fn argument(s: &str) -> &str {
    let mut depth = 0;
    for (i, c) in s.char_indices() {
        match c {
            '(' | '[' | '{' => depth += 1,
            ')' | ']' | '}' if depth == 0 => return &s[..i],
            ')' | ']' | '}' => depth -= 1,
            ',' if depth == 0 => return &s[..i],
            _ => {}
        }
    }
    s
}

/// Every quoted text in `s`.
fn texts(s: &str) -> Vec<&str> {
    let mut found = vec![];
    let mut rest = s;
    while let Some(i) = rest.find(['\'', '"', '`']) {
        let Some(t) = quoted(&rest[i..]) else { break };
        found.push(t);
        rest = &rest[i + t.len() + 2..];
    }
    found
}

/// `app`: the server's folder inside the image.
pub fn pages(src: &[File], app: &str) -> Pages {
    let mut p = Pages::default();
    for f in src {
        // `const __dirname = path.resolve()` is the folder the server starts in
        let started_in = f.text.contains("__dirname = path.resolve()");
        let folder = f.path.rsplit_once('/').map_or("", |(d, _)| d);
        for (pat, page) in [("static(", false), ("rootPath:", false), ("sendFile(", true)] {
            for call in after(&f.text, pat) {
                let mut expr = argument(call).trim();
                let name = ident(expr);
                if !name.is_empty() && name == expr {
                    // a variable: what it was set to, in the same file
                    let Some((_, set)) = f.text.split_once(&format!("{name} =")) else { continue };
                    expr = set.split([';', '\n']).next().unwrap_or("");
                }
                let mut parts = texts(expr);
                if parts.iter().any(|t| t.contains('$')) || parts.is_empty() {
                    continue;
                }
                if page {
                    // the last part may be "index.html" or "dist/index.html"
                    let Some(last) = parts.pop().and_then(|l| l.strip_suffix("index.html")) else { continue };
                    parts.push(last);
                    p.fallback = true;
                }
                let beside = expr.contains("dirname") && !started_in;
                // TypeScript moves src/ to dist/, and a folder next to the code moves along
                if beside && folder.starts_with("src") && f.path.ends_with(".ts") && !parts.iter().any(|t| t.contains("..")) {
                    continue;
                }
                if let Some(d) = join(&if beside { format!("{app}/{folder}") } else { app.to_string() }, &parts).filter(|d| d != app && d != "/") {
                    p.dirs.push(d);
                }
            }
        }
        p.fallback |= f.text.contains("ServeStaticModule");
    }
    p
}

/// `COPY package.json ./` for a build that starts one folder further up.
fn below(line: &str, folder: &str) -> String {
    match line.strip_prefix("COPY ").filter(|r| !folder.is_empty() && !r.starts_with(['-', '<'])).and_then(|r| r.rsplit_once(' ')) {
        Some((from, to)) => {
            let from: Vec<String> = from.split(' ').map(|f| if f == "." { format!("{folder}/") } else { format!("{folder}/{f}") }).collect();
            format!("COPY {} {to}", from.join(" "))
        }
        None => line.into(),
    }
}

/// The path of an address on this computer: `http://localhost:5000/api` -> `/api`.
fn local_path(url: &str, ports: &[u16]) -> Option<String> {
    let rest = url.strip_prefix("http://").or_else(|| url.strip_prefix("https://"))?;
    let (host, path) = rest.find('/').map_or((rest, ""), |i| rest.split_at(i));
    let (name, port) = host.split_once(':')?;
    (["localhost", "127.0.0.1"].contains(&name) && ports.contains(&port.parse().ok()?)).then(|| path.trim_end_matches('/').to_string())
}

/// Uses the project's own Express, so types, caching, ranges and path checks are not ours to get wrong.
const SERVE: &str = r#"// Hands out the built frontend, then passes everything else to the server.
const http = require('http');
const path = require('path');
const dir = '@DIR@';
const strip = @STRIP@; // the development proxy removes these from the address
const page = require('fs').readFileSync(path.join(dir, 'index.html'));
const { emit } = http.Server.prototype;
let files;

// a page address like /products/7 exists only in the browser: index.html instead of the server's 404
function pageInsteadOf404(res) {
  const { end, write, writeHead } = res;
  const is404 = () => !res.headersSent && res.statusCode === 404;
  res.writeHead = (code, ...rest) => {
    if (code !== 404) return writeHead.call(res, code, ...rest);
    res.statusCode = 404;
    return res;
  };
  res.write = (...a) => (is404() ? true : write.apply(res, a));
  res.end = (...a) => {
    const swap = is404();
    Object.assign(res, { end, write, writeHead });
    if (!swap) return end.apply(res, a);
    for (const h of res.getHeaderNames()) if (h !== 'set-cookie') res.removeHeader(h);
    res.statusCode = 200;
    res.setHeader('Content-Type', 'text/html; charset=utf-8');
    res.setHeader('Cache-Control', 'no-cache');
    res.setHeader('Content-Length', page.length);
    return end.call(res, page);
  };
}

http.Server.prototype.emit = function (event, req, res) {
  if (event !== 'request') return emit.apply(this, arguments);
  const app = () => emit.call(this, event, req, res);
  const cut = strip.find((p) => req.url.startsWith(p + '/'));
  if (cut) req.url = req.url.slice(cut.length);
  if (cut || (req.method !== 'GET' && req.method !== 'HEAD')) return app();
  files ??= require('module').createRequire('@APP@/')('express').static(dir, { redirect: false });
  files(req, res, () => {
    if ((req.headers.accept || '').includes('text/html')) pageInsteadOf404(res);
    app();
  });
  return true;
};
"#;

/// Put the only frontend into the only server, when that server can hand it out.
pub fn combine(root: &Path, services: &mut Vec<Service>) {
    let only = |f: &dyn Fn(&Service) -> bool| {
        let mut all = services.iter().enumerate().filter(|(_, s)| f(s)).map(|(i, _)| i);
        all.next().filter(|_| all.next().is_none())
    };
    let (Some(site), Some(server)) = (only(&|s| s.is_static), only(&|s| !s.is_static && s.port.is_some())) else { return };
    let rel = |d: &Path, to: &Path| d.strip_prefix(to).ok().map(slashes);
    let (Some(front), Some(back)) = (rel(&services[site].dir, root), rel(&services[server].dir, root)) else { return };
    let built = services[site].dockerfile.split_once("\n# Run\nFROM nginx").map(|(b, _)| b.to_string());
    // plain pages in the top folder would bring the server's code along
    if !services[site].spa || services[server].pages.is_none() || format!("{front}{back}").contains(' ') || (built.is_none() && front.is_empty()) {
        return;
    }
    let mut f = services.remove(site);
    let s = services.iter_mut().find(|s| !s.is_static && s.port.is_some()).expect("found above");
    let pages = s.pages.take().unwrap_or_default();
    let Some((build, run)) = s.dockerfile.split_once("\n# Run\n") else { return };

    // --- where the server looks for the pages
    let app = if s.whole_project && !back.is_empty() { format!("/app/{back}") } else { "/app".to_string() };
    let name = front.rsplit('/').next().filter(|n| !n.is_empty()).unwrap_or("-");
    let last = |d: &str| d.rsplit('/').next().unwrap_or("").to_string();
    let own = pages.dirs.iter().find(|d| d.split('/').any(|p| p == name)).or_else(|| pages.dirs.iter().find(|d| ["public", "dist", "build", "client", "www", "out"].contains(&last(d).as_str())));
    let strip: Vec<String> = f.proxy.iter().filter(|(_, cut)| *cut).map(|(p, _)| p.clone()).collect();
    let helper = own.is_none() || !pages.fallback || !strip.is_empty();
    let dir = own.cloned().unwrap_or(format!("{app}/public"));

    // --- one address now: the browser asks the server it got the page from
    let ports = [s.host_port, s.port.unwrap_or(0)];
    let mut build_front = built.as_deref().unwrap_or("").replacen("# Build\n", "# Build the frontend\n", 1).replacen(" AS build\n", " AS frontend\n", 1);
    for (k, v) in &mut f.build_args {
        if let Some(path) = local_path(v, &ports) {
            // `"" || "http://localhost:4000"` is the address on this computer again
            let code = sources(&f.dir, &[]);
            if let Some(c) = code.iter().find(|c| path.is_empty() && [" || ", "||"].iter().any(|or| c.text.contains(&format!("env.{k}{or}")))) {
                f.notes.push(format!("{}: an empty {k} (the same address as the page) falls back to localhost there, which only works on this computer. Write `??` instead of `||`", c.path));
            }
            build_front = build_front.replace(&format!("ARG {k}\n"), &format!("ARG {k}={path}\n"));
            *v = path;
        }
    }
    let moved: Vec<(String, String)> = s
        .env
        .values
        .iter()
        .filter_map(|(k, v)| {
            let new = ["localhost", "127.0.0.1"].iter().fold(v.clone(), |t, h| t.replace(&format!("http://{h}:{}", f.host_port), &format!("http://{h}:{}", s.host_port)));
            (new != *v && f.host_port != s.host_port).then(|| (k.clone(), new))
        })
        .collect();
    s.set.extend(moved);

    // --- the Dockerfile
    let lines = |text: &str, folder: &str| text.lines().map(|l| below(l, folder) + "\n").collect::<String>();
    let mut d = String::new();
    if built.is_some() {
        d += &lines(&build_front, if f.whole_project { "" } else { &front });
        d += "\n";
    }
    let mut backend = lines(&build.replacen("# Build\n", "# Build the server\n", 1), if s.whole_project { "" } else { &back });
    if let Some(inside) = rel(&f.dir, &s.dir).filter(|i| !i.is_empty() && !s.whole_project) {
        // copied with the server's folder, but built in its own stage
        let all = below("COPY . .", &back);
        backend = backend.replacen(&format!("{all}\n"), &format!("{all}\nRUN rm -rf {inside}\n"), 1);
    }
    d += &backend;
    d += "\n# Run\n";
    let user = "node:node";
    let mut extra = match &built {
        Some(_) => {
            let from = after(&f.dockerfile, "COPY --from=build ").next().and_then(|r| r.split(' ').next()).unwrap_or("/app/dist");
            format!("COPY --from=frontend --chown={user} {from} {dir}\n")
        }
        None => format!("COPY --chown={user} {front}/ {dir}/\n"),
    };
    if helper {
        let js = SERVE.replace("@DIR@", &dir).replace("@APP@", &app).replace("@STRIP@", &serde_json::Value::from(strip).to_string());
        extra += &format!("COPY <<'EOF' /serve-frontend.cjs\n{js}EOF\nENV NODE_OPTIONS=\"--require /serve-frontend.cjs\"\n");
        if own.is_none() {
            s.notes.push("its code does not hand out the frontend, so the image does that with a small file of its own (serve-frontend.cjs, in the Dockerfile). Your code stays as it is".into());
        }
    }
    d += &run.replacen("USER node\n", &format!("{extra}USER node\n"), 1);
    s.dockerfile = d;
    s.what = format!("{} + {}", f.what, s.what);
    s.build_args.append(&mut f.build_args);
    s.ignore.append(&mut f.ignore);
    s.notes.append(&mut f.notes);
    s.notes.push("the frontend is built into the server's folder: one image, one address. For an image each: `docker init --separate`".into());
    s.whole_project = true;
    s.combined = true;
}
