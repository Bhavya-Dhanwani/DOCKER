//! Small projects on disk, and what `docker init` makes of them (no internet, nothing installed).
use super::*;

struct Dir(PathBuf);

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn make(name: &str, files: &[(&str, &str)]) -> Dir {
    let base = std::env::temp_dir().join(format!("sasta-init-{}-{name}", std::process::id()));
    let _ = fs::remove_dir_all(&base);
    for (p, t) in files {
        let f = base.join("shop").join(p);
        fs::create_dir_all(f.parent().unwrap()).unwrap();
        fs::write(f, t).unwrap();
    }
    Dir(base)
}

/// Every Dockerfile must parse with our own builder and the compose file must be YAML.
fn go(d: &Dir) -> (BTreeMap<String, String>, Vec<String>) {
    go_as(d, false)
}

fn go_as(d: &Dir, separate: bool) -> (BTreeMap<String, String>, Vec<String>) {
    let p = plan(&d.0.join("shop"), &mut Versions::for_tests(), separate).unwrap();
    for (path, text) in &p.files {
        assert!(!text.contains("@PROXY@") && !text.contains("@PORT@") && !text.contains("@SERVICE@"), "{path}\n{text}");
        if path.ends_with("Dockerfile") {
            docker_image::dockerfile::parse(text).unwrap_or_else(|e| panic!("{path}: {e}\n{text}"));
        }
        if path.ends_with(".yaml") {
            serde_yaml::from_str::<serde_yaml::Value>(text).unwrap_or_else(|e| panic!("{e}\n{text}"));
        }
    }
    (p.files.into_iter().collect(), p.notes)
}

#[track_caller]
fn has(text: &str, parts: &[&str]) {
    for p in parts {
        assert!(text.contains(p), "missing {p:?} in\n{text}");
    }
}

#[test]
fn mern() {
    let d = make(
        "mern",
        &[
            ("package.json", r#"{"scripts":{"dev":"concurrently \"npm run dev --prefix server\" \"npm run dev --prefix client\""},"devDependencies":{"concurrently":"9"}}"#),
            ("client/package.json", r#"{"scripts":{"dev":"vite","build":"vite build"},"dependencies":{"react":"19"},"devDependencies":{"vite":"7"}}"#),
            ("client/package-lock.json", "{}"),
            ("client/index.html", "<div id=root>"),
            ("client/.env", "VITE_API_URL=http://localhost:5000/api\n"),
            ("client/vite.config.js", "export default { server: { proxy: { '/api': { target: 'http://localhost:5000' }, '/socket.io': 'http://localhost:5000' } } }"),
            ("server/package.json", r#"{"engines":{"node":"^18.0.0"},"scripts":{"start":"nodemon server.js"},"dependencies":{"express":"5","mongoose":"8"}}"#),
            ("server/package-lock.json", "{}"),
            ("server/server.js", "const p = process.env.PORT || 5000; mongoose.connect(process.env.MONGO_URI || 'mongodb://localhost:27017/x'); app.listen(p)"),
            ("server/.env", "MONGO_URI=mongodb://127.0.0.1:27017/shopdb\nJWT_SECRET=topsecret\nNODE_ENV=development\n"),
        ],
    );
    // one image: the pages go into the server's public folder, and the browser asks the address it came from
    let (f, _) = go(&d);
    assert_eq!(f.keys().collect::<Vec<_>>(), [".dockerignore", "Dockerfile", "compose.yaml"]);
    has(&f["Dockerfile"], &["COPY client/package.json client/package-lock.json ./", "ARG VITE_API_URL=/api\n", "COPY server/ .", "COPY --from=frontend --chown=node:node /app/dist /app/public", "--require /serve-frontend.cjs", r#"CMD ["node", "server.js"]"#]);
    has(&f["compose.yaml"], &["\"5000:5000\"", "${VITE_API_URL:-/api}", "./server/.env", "mongodb://mongo:27017/shopdb"]);
    assert!(!f["compose.yaml"].contains("5173") && !f["Dockerfile"].contains("nginx"));
    assert!(!f.values().any(|t| t.contains("topsecret")), "a secret was copied");

    let (f, notes) = go_as(&d, true);
    assert_eq!(f.len(), 5, "{:?}", f.keys()); // two images, two ignore files, one compose
    has(&f["client/Dockerfile"], &["npm ci", "ARG VITE_API_URL", "FROM nginx:", "try_files $uri $uri/ /index.html", "location /api {", "proxy_pass http://server:5000;", "location /socket.io {"]);
    // 18 is out of support, and 22 soon
    has(&f["server/Dockerfile"], &["FROM node:24-slim", "npm prune --omit=dev", "USER node", "EXPOSE 5000", r#"CMD ["node", "server.js"]"#]);
    let y = &f["compose.yaml"];
    has(y, &["\"5173:80\"", "\"5000:5000\"", "mongodb://mongo:27017/shopdb", "image: mongo:8.0", "condition: service_healthy", "NODE_ENV: \"production\"", "${VITE_API_URL:-http://localhost:5000/api}"]);
    assert!(!f.values().any(|t| t.contains("topsecret")), "a secret was copied");
    has(&f["server/.dockerignore"], &["**/.env\n", "**/node_modules"]);
    assert!(notes.is_empty(), "{notes:?}");
}

#[test]
fn remote_database_and_no_program() {
    let d = make("atlas", &[("package.json", r#"{"scripts":{"start":"node index.js"},"dependencies":{"express":"5","mongoose":"8"}}"#), ("index.js", "app.listen(4000)"), (".env", "MONGO_URI=mongodb+srv://u:pw@c0.abc.mongodb.net/x\n")]);
    let (f, notes) = go(&d);
    assert!(!f["compose.yaml"].contains("mongo") && !f["compose.yaml"].contains("pw@"));
    assert!(notes.iter().any(|n| n.contains("c0.abc.mongodb.net")));
    has(&f["Dockerfile"], &["EXPOSE 4000", "npm install"]);
    let d = make("empty", &[("notes.txt", "x")]);
    assert!(plan(&d.0.join("shop"), &mut Versions::for_tests(), true).is_err());
}

#[test]
fn php_plain_and_laravel() {
    let d = make("php", &[("index.php", "<?php $c = new mysqli(getenv('DB_HOST'), getenv('DB_USER'), getenv('DB_PASS'), getenv('DB_NAME')); imagecreate(1,1);"), ("shop.sql", "create table t(i int);")]);
    let (f, _) = go(&d);
    has(&f["Dockerfile"], &["FROM php:8.5-apache", "docker-php-ext-install -j\"$(nproc)\" mysqli gd", "libpng-dev", "COPY . /var/www/html"]);
    has(&f["compose.yaml"], &["DB_HOST: \"mysql\"", "DB_USER: \"app\"", "DB_NAME: \"shop\"", "MYSQL_DATABASE: \"shop\"", "./shop.sql:/docker-entrypoint-initdb.d/init.sql:ro", "\"8080:80\""]);

    let d = make(
        "laravel",
        &[("artisan", ""), ("composer.json", r#"{"require":{"php":"^8.4","laravel/framework":"^12"}}"#), ("composer.lock", r#"{"packages":[{"require":{"ext-intl":"*","ext-json":"*"}}]}"#), ("public/index.php", ""), ("package.json", r#"{"scripts":{"build":"vite build"}}"#), (".env", "APP_KEY=base64:x\nDB_CONNECTION=pgsql\nDB_HOST=127.0.0.1\nDB_DATABASE=blog\n")],
    );
    let (f, _) = go(&d);
    has(&f["Dockerfile"], &["AS assets", "/var/www/html/public!", "pdo_pgsql", "intl", "composer install --no-dev", "storage bootstrap/cache", "public/build"]);
    has(&f["compose.yaml"], &["DB_HOST: \"postgres\"", "DB_DATABASE: \"blog\"", "postgres-data:/var/lib/postgresql\n"]);
    assert_eq!(f.len(), 3, "the assets are not a program of their own: {:?}", f.keys());
}

#[test]
fn python_servers() {
    let d = make("fastapi", &[("requirements.txt", "fastapi==0.1\npsycopg2-binary\n"), ("app/main.py", "from app.db import x\napp = FastAPI(title='x')\n"), (".env", "DATABASE_URL=postgresql+psycopg2://me:pw@localhost/shop\n")]);
    let (f, _) = go(&d);
    has(&f["Dockerfile"], &["FROM python:3.14 AS build", "pip install --no-cache-dir uvicorn", r#"CMD ["uvicorn", "app.main:app", "--host", "0.0.0.0", "--port", "8000"]"#, "USER app"]);
    has(&f["compose.yaml"], &["postgresql+psycopg2://app:${COMPOSE_DB_PASSWORD:-app}@postgres:5432/shop"]);
    let d = make("flask", &[("backend/requirements.txt", "Flask\ngunicorn\n"), ("backend/server.py", "from flask import Flask\napp = Flask(__name__)\napp.run(port=5050)"), ("frontend/index.html", "<p>")]);
    let (f, _) = go(&d);
    has(&f["backend/Dockerfile"], &[r#""gunicorn", "server:app", "--bind", "0.0.0.0:5050""#]);
    has(&f["frontend/Dockerfile"], &["COPY . /usr/share/nginx/html", "=404"]);
    let d = make("django", &[("manage.py", ""), ("requirements.txt", "Django\n"), ("shop/wsgi.py", ""), ("shop/__init__.py", "")]);
    has(&go(&d).0["Dockerfile"], &["exec gunicorn shop.wsgi --bind 0.0.0.0:8000", "pip install --no-cache-dir gunicorn"]);
}

#[test]
fn other_languages() {
    let d = make("go", &[("go.mod", "module x\n\ngo 1.21\n\nrequire github.com/jackc/pgx/v5 v5\n"), ("cmd/api/main.go", "package main\nimport \"net/http\"\nfunc main() { http.ListenAndServe(\":9000\", nil) }")]);
    has(&go(&d).0["Dockerfile"], &["FROM golang:1.27", "-o /server ./cmd/api", "EXPOSE 9000"]);
    let d = make("spring", &[("pom.xml", "<parent><artifactId>spring-boot-starter-parent</artifactId></parent><java.version>17</java.version><artifactId>mysql-connector-j</artifactId>"), ("src/main/java/x/App.java", "package x;\nclass App { public static void main(String[] a) { SpringApplication.run(App.class); } }"), ("src/main/resources/application.properties", "server.port=8081\nspring.datasource.url=jdbc:mysql://localhost:3306/shop\n")]);
    let (f, _) = go(&d);
    has(&f["Dockerfile"], &["maven:3-eclipse-temurin-17", "eclipse-temurin:17-jre", "EXPOSE 8081"]);
    has(&f["compose.yaml"], &["SPRING_DATASOURCE_URL: \"jdbc:mysql://mysql:3306/shop\"", "SPRING_DATASOURCE_USERNAME: \"app\""]);
    let d = make("net", &[("Api/Api.csproj", "<Project Sdk=\"Microsoft.NET.Sdk.Web\"><TargetFramework>net8.0</TargetFramework></Project>")]);
    has(&go(&d).0["Api/Dockerfile"], &["dotnet/sdk:10.0", "DOTNET_ROLL_FORWARD=Major", r#"ENTRYPOINT ["dotnet", "Api.dll"]"#]);
    let d = make("rust", &[("Cargo.toml", "[package]\nname = \"api\"\n[dependencies]\naxum = \"0.8\"\n"), ("src/main.rs", "bind(\"0.0.0.0:3000\")")]);
    has(&go(&d).0["Dockerfile"], &["target/release/api", "EXPOSE 3000"]);
    let d = make("ruby", &[("Gemfile", "ruby \"3.4.1\"\ngem \"sinatra\"\n"), ("app.rb", "")]);
    has(&go(&d).0["Dockerfile"], &["FROM ruby:3.4", "EXPOSE 4567"]);
}

#[test]
fn workspaces_and_next() {
    let d = make(
        "mono",
        &[
            ("package.json", r#"{"workspaces":["apps/*"]}"#),
            ("package-lock.json", "{}"),
            ("apps/web/package.json", r#"{"name":"web","scripts":{"build":"next build","start":"next start"},"dependencies":{"next":"16"}}"#),
            ("apps/api/package.json", r#"{"name":"api","scripts":{"build":"tsc","start":"node dist/index.js"},"dependencies":{"express":"5"}}"#),
            ("apps/lib/package.json", r#"{"name":"lib","main":"index.js"}"#),
            ("apps/lib/index.js", "module.exports = 1"),
        ],
    );
    let (f, _) = go(&d);
    has(&f["compose.yaml"], &["context: \".\"", "dockerfile: \"apps/web/Dockerfile\"", "\"3000:3000\"", "\"3001:3000\""]);
    has(&f["apps/api/Dockerfile"], &["WORKDIR /app/apps/api", r#"CMD ["node", "dist/index.js"]"#]);
    assert!(f.contains_key(".dockerignore") && !f.keys().any(|k| k.contains("lib")));

    let d = make("bot", &[("package.json", r#"{"scripts":{"start":"node bot.js"},"dependencies":{"discord.js":"14"}}"#), ("bot.js", "client.login(process.env.TOKEN)")]);
    let (f, _) = go(&d);
    assert!(!f["Dockerfile"].contains("HEALTHCHECK") && !f["compose.yaml"].contains("ports:"));
}

#[test]
fn several_programs_in_one_build() {
    let main = "package demo.web;\npublic class App { public static void main(String[] a) { new ServerSocket(9001); } }";
    let d = make("modules", &[("pom.xml", "<packaging>pom</packaging><java.version>21</java.version>"), ("core/pom.xml", "<artifactId>postgresql</artifactId>"), ("core/src/main/java/Lib.java", "class Lib {}"), ("web/pom.xml", "<x/>"), ("web/src/main/java/demo/web/App.java", main)]);
    let (f, _) = go(&d);
    has(&f["Dockerfile"], &["-pl web -am package", "web/target/classes", r#""classes:lib/*", "demo.web.App""#, "EXPOSE 9001"]);
    has(&f["compose.yaml"], &["image: postgres:"]); // the driver is in the library
    let d = make("gradle", &[("settings.gradle.kts", ""), ("gradlew", ""), ("gradle/wrapper/gradle-wrapper.jar", ""), ("gradle/wrapper/gradle-wrapper.properties", "distributionUrl=x/distributions/gradle-8.10-bin.zip"), ("app/build.gradle.kts", "application { mainClass = \"demo.App\" }"), ("app/src/main/kotlin/demo/App.kt", "package demo\nfun main() {}")]);
    has(&go(&d).0["Dockerfile"], &["eclipse-temurin:21-jdk", ":app:collectForImage", "\"demo.App\""]); // Gradle 8.10 does not run on Java 25
    let d = make(
        "ws",
        &[("Cargo.toml", "[workspace]\nmembers = [\"crates/*\"]\n[workspace.dependencies]\naxum = \"0.8\"\nsqlx = { version = \"0.8\", features = [\"postgres\"] }\n"), ("crates/api/Cargo.toml", "[package]\nname = \"shop-api\"\n[dependencies]\naxum.workspace = true\nsqlx = { workspace = true }\n"), ("crates/api/src/main.rs", "env::var(\"DATABASE_URL\"); bind(\"0.0.0.0:3000\")"), ("crates/job/Cargo.toml", "[package]\nname = \"job\"\n"), ("crates/job/src/main.rs", ""), ("crates/lib/Cargo.toml", "[package]\nname = \"lib\"\n"), ("crates/lib/src/lib.rs", "")],
    );
    let (f, _) = go(&d);
    has(&f["crates/api/Dockerfile"], &["-p shop-api --bin shop-api", "EXPOSE 3000"]);
    assert!(!f["crates/job/Dockerfile"].contains("EXPOSE") && !f.keys().any(|k| k.contains("lib")));
    has(&f["compose.yaml"], &["dockerfile: \"crates/api/Dockerfile\"", "postgresql://app:", "restart: on-failure"]);
}

#[test]
fn less_common_languages() {
    for (name, files, wanted) in [
        ("deno", &[("deno.json", "{}"), ("main.ts", "Deno.serve({ port: 8110 }, f)")][..], &["FROM denoland/deno:", "EXPOSE 8110", r#"["deno", "run", "-A", "main.ts"]"#][..]),
        ("elixir", &[("mix.exs", "[app: :shop, elixir: \"~> 1.15\", deps: [{:phoenix, \"1.8\"}, {:postgrex, \"1\"}]]")], &["FROM elixir:1.19 ", "SECRET_KEY_BASE", "mix phx.server", "EXPOSE 4000"]),
        ("scala", &[("build.sbt", ""), ("Main.scala", "package demo\nobject Main extends App")], &["sbt", r#""demo.Main""#]),
        ("dart", &[("pubspec.yaml", "name: x"), ("bin/server.dart", "import 'package:shelf/shelf.dart'; serve(h, '0.0.0.0', 8113)")], &["dart compile exe bin/server.dart", "EXPOSE 8113"]),
        ("swift", &[("Package.swift", ".executableTarget(name: \"hello\")")], &["swift build -c release --product hello"]),
        ("cmake", &[("CMakeLists.txt", "project(shop CXX)\nadd_executable(${PROJECT_NAME} main.cpp)"), ("main.cpp", "#include <curl/curl.h>\nint main() {}")], &["cmake --build", "-name 'shop'", "libcurl4-openssl-dev"]),
        ("c", &[("main.c", "int main(void) {}"), ("util.c", "int f;"), ("other.c", "int main() {}")], &["gcc -O2 -I. -Iinclude -o /server 'main.c' 'util.c' "]),
        ("java", &[("src/demo/Main.java", "package demo;\nclass Main { public static void main(String[] a) {} }")], &["javac", r#""demo.Main""#]),
    ] {
        let (f, _) = go(&make(name, files));
        has(&f["Dockerfile"], wanted);
        assert_eq!(f.len(), 3, "{name}");
    }
    let d = make("blazor", &[("Web.csproj", "<Project Sdk=\"Microsoft.NET.Sdk.BlazorWebAssembly\"><TargetFramework>net10.0</TargetFramework></Project>")]);
    has(&go(&d).0["Dockerfile"], &["COPY --from=build /out/wwwroot /usr/share/nginx/html"]);
    let d = make("flutter", &[("pubspec.yaml", "dependencies:\n  flutter:\n    sdk: flutter"), ("lib/main.dart", "")]);
    assert!(plan(&d.0.join("shop"), &mut Versions::for_tests(), true).is_err());
}

#[test]
fn a_server_that_already_hands_out_its_frontend() {
    let web = [("frontend/package.json", r#"{"scripts":{"build":"vite build"},"dependencies":{"react":"19"},"devDependencies":{"vite":"7"}}"#), ("frontend/index.html", "")];
    let server = "const __dirname = path.resolve();\napp.use(express.static(path.join(__dirname, '/frontend/dist')));\napp.get('*', (q, r) => r.sendFile(path.resolve(__dirname, 'frontend', 'dist', 'index.html')));\napp.listen(5001)";
    let top = ("package.json", r#"{"scripts":{"build":"npm run build --prefix frontend","start":"node backend/server.js"},"dependencies":{"express":"4"}}"#);
    let (f, _) = go(&make("tutorial", &[&web[..], &[top, ("backend/server.js", server)]].concat()));
    has(&f["Dockerfile"], &["RUN rm -rf frontend\n", "/app/dist /app/frontend/dist\n", r#"CMD ["node", "backend/server.js"]"#]);
    assert!(!f["Dockerfile"].contains("serve-frontend"), "its own code does that");

    // a server in another language, or two servers: an image each
    let (f, _) = go(&make("flask-react", &[&web[..], &[("api/requirements.txt", "Flask\n"), ("api/app.py", "app = Flask(__name__)")]].concat()));
    assert!(f.contains_key("frontend/Dockerfile") && f.contains_key("api/Dockerfile"));
    let api = r#"{"scripts":{"start":"node index.js"},"dependencies":{"express":"5"}}"#;
    let (f, _) = go(&make("two-servers", &[&web[..], &[("a/package.json", api), ("a/index.js", "app.listen(1000)"), ("b/package.json", api), ("b/index.js", "app.listen(2000)")]].concat()));
    assert!(["a/Dockerfile", "b/Dockerfile", "frontend/Dockerfile"].iter().all(|k| f.contains_key(*k)));
}

#[test]
fn where_a_server_looks_for_pages() {
    let at = |path: &str, code: &str| {
        let p = onebox::pages(&[project::File { path: path.into(), text: code.into() }], "/app");
        (p.dirs, p.fallback)
    };
    assert_eq!(at("src/index.js", "app.use(express.static(path.join(__dirname, '../public')))"), (vec!["/app/public".into()], false));
    assert_eq!(at("index.js", "app.use(express.static('build')); res.sendFile('index.html', { root })"), (vec!["/app/build".into()], true));
    assert_eq!(at("index.js", "const dir = path.join(__dirname, 'dist');\nexpress.static(dir)").0, ["/app/dist"]);
    assert!(at("index.js", "express.static(process.env.DIR)").0.is_empty());
}

#[test]
fn started_inside_a_part() {
    let d = make("inside", &[("package.json", r#"{"workspaces":["apps/*"]}"#), ("apps/api/package.json", "{}"), ("client/package.json", "{}"), ("client/package-lock.json", "{}"), ("server/package.json", "{}")]);
    let top = d.0.join("shop");
    assert_eq!(project::workspace_top(&top.join("apps/api")), Some(top.clone()));
    assert_eq!(project::workspace_top(&top.join("client")), None, "it has a lock file of its own");
    assert_eq!(other_half(&top.join("client")).as_deref(), Some("server"));
}

#[test]
fn settings_taken_out_of_process_env_and_a_database_port() {
    let code = "const {\n  MYSQL_HOST: HOST,\n  MYSQL_USER: USER,\n  MYSQL_PASSWORD = 'x', other\n} = process.env;\npool({ port: 3306 });\napp.listen(3000)";
    let (f, _) = go(&make("todo", &[("package.json", r#"{"scripts":{"start":"node index.js"},"dependencies":{"express":"5","mysql2":"3"}}"#), ("index.js", code)]));
    let c = &f["compose.yaml"];
    assert!(c.contains("\"3000:3000\"") && c.contains("MYSQL_HOST: \"mysql\"") && c.contains("MYSQL_USER: \"app\""), "{c}");
}
