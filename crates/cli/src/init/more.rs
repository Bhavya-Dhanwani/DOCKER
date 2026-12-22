//! Languages where one folder can hold several programs (Java, Kotlin, Scala, Rust), and the less common ones.
use super::{
    project::{after, env, folders, ident, port, quoted, read, slashes, sources, value, Db, Env, File, PASSWORD},
    stacks::{bash_check, compiled_dbs, data_folders, exec, exists, first, hardcoded_note, listen_port, Ctx, Service},
    versions::{self as ver, number},
};
use std::path::{Path, PathBuf};

/// A small Linux with the same C library as the images that compile (`-trixie`).
const DEBIAN: &str = "FROM debian:trixie-slim\nRUN apt-get update && apt-get install -y --no-install-recommends ca-certificates";
const DEBIAN_END: &str = " && rm -rf /var/lib/apt/lists/* && useradd --create-home app\nWORKDIR /app\n";
/// Rails and Phoenix refuse to start without this. A random one works; people are logged out when the container restarts.
pub const SECRET: &str = r#"export SECRET_KEY_BASE="${SECRET_KEY_BASE:-$(head -c 48 /dev/urandom | base64 | tr -d '\n')}"; "#;

/// Text of the first of these files that exists.
fn either(dir: &Path, files: &[&str]) -> Option<String> {
    files.iter().find_map(|f| read(&dir.join(f)))
}

/// Where a program's image is built. A project with one program is built from its own folder. Several programs that share
/// code each need the whole project, and go to the folder of the build with `WORKDIR`.
fn placed(cx: &Ctx, base: &Path, module: &Path, alone: bool, what: &str, port: Option<u16>) -> (Service, String) {
    let mut s = Service::new(if alone { base } else { module }, what, port);
    let mut copy = "WORKDIR /src\nCOPY . .\n".to_string();
    if !alone {
        s.whole_project = true;
        let rel = slashes(base.strip_prefix(cx.root).unwrap_or(base));
        if !rel.is_empty() {
            copy += &format!("WORKDIR /src/{rel}\n");
        }
    }
    (s, copy)
}

// ---------------------------------------------------------------- Rust

pub fn is_rust_program(dir: &Path) -> bool {
    read(&dir.join("Cargo.toml")).is_some_and(|t| exists(dir, "src/main.rs") || exists(dir, "src/bin") || t.contains("[[bin]]"))
}

pub fn rust(cx: &mut Ctx, base: &Path) -> Vec<Service> {
    let top = read(&base.join("Cargo.toml")).unwrap_or_default();
    let mut crates: Vec<PathBuf> = if top.contains("[workspace]") { folders(base) } else { vec![base.into()] };
    crates.retain(|d| is_rust_program(d) && !d.ends_with("xtask"));
    if !crates.is_empty() {
        cx.versions.pick(&ver::RUST, None);
    }
    // code next to this folder: `common = { path = "../common" }`
    let outside = base != cx.root && top.contains("path = \"../");
    let alone = crates.len() == 1 && !outside;
    crates.iter().map(|dir| rust_program(cx, base, dir, alone, &top)).collect()
}

fn rust_program(cx: &mut Ctx, base: &Path, dir: &Path, alone: bool, top: &str) -> Service {
    let own = read(&dir.join("Cargo.toml")).unwrap_or_default();
    // `axum.workspace = true` takes version and features from the top file
    let shared = top.lines().filter(|l| l.split_once('=').is_some_and(|(n, _)| { let n = n.trim(); !n.is_empty() && own.lines().any(|o| o.trim().strip_prefix(n).is_some_and(|r| r.starts_with([' ', '.', '=']) && r.contains("workspace"))) }));
    let deps = shared.fold(own.clone(), |t, l| t + "\n" + l);
    let src = sources(dir, cx.others);
    let e = env(dir, &src);
    let package = after(&own, "[package]").next().and_then(|t| value(t, "name")).unwrap_or("app".into());
    let in_bin = || std::fs::read_dir(dir.join("src/bin")).ok()?.flatten().map(|f| f.path().file_stem().unwrap_or_default().to_string_lossy().into_owned()).min();
    let bin = value(&own, "default-run").or_else(|| after(&own, "[[bin]]").next().and_then(|t| value(t, "name"))).or_else(|| exists(dir, "src/main.rs").then(|| package.clone())).or_else(in_bin).unwrap_or(package.clone());
    let has = |n: &str| deps.lines().any(|l| l.trim().strip_prefix(n).is_some_and(|r| r.starts_with([' ', '=', '.'])));
    let kit = [("actix-web", "Rust (Actix)"), ("axum", "Rust (axum)"), ("rocket", "Rust (Rocket)"), ("warp", "Rust (warp)"), ("poem", "Rust (Poem)"), ("salvo", "Rust (Salvo)"), ("tide", "Rust (Tide)"), ("tonic", "Rust (gRPC)"), ("hyper", "Rust (hyper)")].into_iter().find(|(n, _)| has(n));
    let listens = kit.is_some() || src.iter().any(|f| f.text.contains("TcpListener::bind"));
    let p = listen_port(&e, &src, &["0.0.0.0:", "127.0.0.1:", "localhost:", "0.0.0.0\", ", "127.0.0.1\", ", "PORT\")", "0, 0, 0, 0], ", "127, 0, 0, 1], "], if kit.is_some_and(|k| k.0 == "rocket") { 8000 } else { 8080 });
    let (mut s, copy) = placed(cx, base, dir, alone, kit.map_or("Rust", |k| k.1), listens.then_some(p));
    s.dbs = compiled_dbs(&deps);
    let (mut tools, mut libs) = (String::new(), String::from(" openssl"));
    if ["prost-build", "tonic-build", "tonic-prost-build"].iter().any(|n| has(n)) {
        tools = "RUN apt-get update && apt-get install -y --no-install-recommends protobuf-compiler\n".into();
    }
    if has("diesel") {
        for (feature, lib) in [("postgres", " libpq5"), ("mysql", " libmariadb3"), ("sqlite", " libsqlite3-0")] {
            libs += if deps.contains(&format!("\"{feature}\"")) { lib } else { "" };
        }
    }
    if exists(base, ".sqlx") || exists(dir, ".sqlx") {
        tools += "ENV SQLX_OFFLINE=true\n";
    } else if src.iter().any(|f| ["query!(", "query_as!(", "query_scalar!("].iter().any(|q| f.text.contains(q))) {
        s.notes.push("sqlx's query! macros need the database while compiling: run `cargo sqlx prepare` once (add --workspace in a workspace), so the image builds without it".into());
    }
    let locked = if exists(base, "Cargo.lock") { "--locked " } else { "" };
    let mut d = format!("# Build\nFROM rust:1-trixie AS build\n{tools}{copy}RUN cargo build --release {locked}-p {package} --bin {bin} && cp target/release/{bin} /server\n\n# Run\n{DEBIAN}{libs}{DEBIAN_END}COPY --from=build /server /usr/local/bin/server\n{}USER app\n", if alone { data_folders(dir) } else { String::new() });
    if listens {
        d += &format!("EXPOSE {p}\n{}", bash_check(p));
        s.set.push(("PORT".into(), p.to_string()));
        if kit.is_some_and(|k| k.0 == "rocket") {
            s.set.extend([("ROCKET_ADDRESS".into(), "0.0.0.0".into()), ("ROCKET_PORT".into(), p.to_string())]);
        } else if let Some(f) = src.iter().find(|f| ["127.0.0.1:", "localhost:", "127.0.0.1\", ", "127, 0, 0, 1]"].iter().any(|h| after(&f.text, h).any(|r| port(r) == Some(p)))) {
            s.notes.push(format!("{}: the server listens on 127.0.0.1 only, so nothing outside its container can reach it; listen on 0.0.0.0", f.path));
        }
    }
    s.dockerfile = d + "CMD [\"server\"]\n";
    s.ignore.push("target");
    s.env = e;
    hardcoded_note(&src, &mut s);
    s
}

// ---------------------------------------------------------------- Java, Kotlin, Scala

const GRADLE: [&str; 2] = ["build.gradle", "build.gradle.kts"];
const GRADLE_TOP: [&str; 2] = ["settings.gradle", "settings.gradle.kts"];

pub fn is_java_build(dir: &Path) -> bool {
    exists(dir, "pom.xml") || first(dir, &GRADLE).is_some() || first(dir, &GRADLE_TOP).is_some()
}

/// The class to start: `demo.Main`, or `demo.MainKt` for a function in Main.kt.
fn main_class(src: &[File]) -> Option<String> {
    let mut found: Vec<(bool, String)> = src
        .iter()
        .filter_map(|f| {
            let (path, ext) = f.path.rsplit_once('.')?;
            let stem = path.rsplit('/').next()?;
            let object = || after(&f.text, "object ").next().map(|t| ident(t).to_string());
            let name = match ext {
                "java" if f.text.contains("void main(") => stem.to_string(),
                "kt" if f.text.contains("fun main(") => stem[..1].to_uppercase() + &stem[1..] + "Kt",
                "scala" if f.text.contains("@main") => after(&f.text, "@main").next().and_then(|t| after(t, "def ").next()).map(|t| ident(t).to_string())?,
                "scala" if ["def main(", "extends App", "extends IOApp", "extends ZIOAppDefault"].iter().any(|m| f.text.contains(m)) => object()?,
                _ => return None,
            };
            let package = f.text.lines().find_map(|l| l.trim().strip_prefix("package ")).map(|p| p.split([';', ' ']).next().unwrap_or("").trim());
            let usual = f.text.contains("SpringApplication") || f.text.contains("runApplication") || ["Main", "MainKt", "App", "AppKt", "Application", "ApplicationKt"].contains(&name.as_str());
            Some((!usual, package.filter(|p| !p.is_empty()).map_or(name.clone(), |p| format!("{p}.{name}"))))
        })
        .collect();
    found.sort_by_key(|(unusual, name)| (*unusual, name.matches('.').count()));
    found.into_iter().next().map(|(_, n)| n)
}

/// The newest Java the project's own Gradle runs on; it says nothing about newer ones it does not know yet.
fn gradle_java(base: &Path) -> Option<&'static str> {
    let v = number(after(&read(&base.join("gradle/wrapper/gradle-wrapper.properties"))?, "distributions/gradle-").next()?)?;
    if v < vec![8, 5] { Some("17") } else if v < vec![9, 1] { Some("21") } else { None }
}

pub fn java(cx: &mut Ctx, base: &Path) -> Vec<Service> {
    let maven = exists(base, "pom.xml");
    let text = |d: &Path| if maven { read(&d.join("pom.xml")) } else { either(d, &GRADLE) };
    let mut modules: Vec<(PathBuf, String)> = folders(base).into_iter().filter_map(|d| text(&d).map(|t| (d, t))).filter(|(d, _)| !d.ends_with("buildSrc") && !slashes(d).contains("build-logic")).collect();
    let plain = modules.is_empty();
    if plain {
        modules.push((base.into(), String::new()));
    }
    let top = text(base).unwrap_or_default();
    let folders: Vec<PathBuf> = modules.iter().map(|m| m.0.clone()).chain(cx.others.iter().cloned()).collect();
    let mut programs = vec![];
    let mut shared = String::new();
    for (dir, build) in &modules {
        let src = sources(dir, &folders);
        let named = value(build, "mainClass").or_else(|| value(build, "start-class")).or_else(|| after(build, "mainClass").chain(after(build, "mainClassName")).find_map(|t| quoted(t.trim_start_matches([' ', '=', '(']).trim_start_matches(".set(")).map(String::from)));
        let main = named.filter(|n| !n.contains('$')).or_else(|| main_class(&src));
        let war = value(build, "packaging").as_deref() == Some("war") || build.contains("id 'war'") || build.contains("id(\"war\")") || build.lines().any(|l| l.trim() == "war");
        let quarkus = build.contains("io.quarkus") && !build.contains("<packaging>pom<");
        if build.contains("com.android.") {
            continue;
        }
        if main.is_some() || war || quarkus {
            programs.push((dir.clone(), build.clone(), src, main, war, quarkus));
        } else {
            shared += build; // a library: its database driver is the program's too
        }
    }
    let alone = programs.len() == 1;
    programs
        .into_iter()
        .map(|(dir, build, src, main, war, quarkus)| {
            let build = format!("{build}\n{top}");
            let asked = if maven { ["java.version", "maven.compiler.release", "release", "maven.compiler.source"].iter().find_map(|k| value(&build, k)) } else { after(&build, "JavaLanguageVersion.of(").chain(after(&build, "jvmToolchain(")).next().map(|t| ident(t).to_string()).or_else(|| after(&build, "sourceCompatibility").next().and_then(|t| number(t.lines().next()?)).map(|v| v.iter().map(u32::to_string).collect::<Vec<_>>().join("."))) };
            let asked = asked.filter(|v| !v.contains('$') && number(v).is_some()).map(|v| v.trim_start_matches("1.").to_string());
            let file = if maven { "pom.xml" } else { "build.gradle" };
            let wanted = asked.clone().map(|v| (v, file.to_string())).or_else(|| gradle_java(base).map(|v| (v.to_string(), "the project's Gradle version".into())));
            let v = cx.versions.pick(&ver::JAVA, wanted).cycle;
            let spring = src.iter().any(|f| f.text.contains("SpringApplication") || f.text.contains("runApplication<") || f.text.contains("SpringBootServletInitializer"));
            let mut e = env(&dir, &src);

            // --- settings and port
            let resources = dir.join("src/main/resources");
            let settings = ["application.properties", "application.yml", "application.yaml", "application.conf"].iter().filter_map(|f| read(&resources.join(f))).collect::<Vec<_>>().join("\n");
            // `${PORT:8081}` means 8081 here
            let plain_port = |v: String| port(v.trim_end_matches('}').rsplit(':').next().unwrap_or(""));
            let below = |section: &str| after(&settings, section).next().and_then(|t| value(t, "port")).and_then(plain_port);
            let set_port = value(&settings, "server.port").or_else(|| value(&settings, "quarkus.http.port")).and_then(plain_port).or_else(|| below("server:")).or_else(|| below("deployment {"));
            let kits = ["HttpServer", "ServerSocket", "io.ktor", "io.javalin", "spark.Spark", "io.vertx", "io.undertow", "org.eclipse.jetty", "io.micronaut", "io.helidon", "org.http4k", "io.grpc"];
            let web = spring && (set_port.is_some() || ["starter-web", "starter.web", "starter-jetty", "starter-actuator", "starter-graphql", "starter-data-rest"].iter().any(|k| format!("{build}{shared}").contains(k)));
            let listens = war || quarkus || web || (!spring && src.iter().any(|f| kits.iter().any(|k| f.text.contains(k))));
            let p = if war && !spring { 8080 } else { set_port.unwrap_or_else(|| if spring || quarkus { 8080 } else { listen_port(&e, &src, &["InetSocketAddress(", "ServerSocket(", ".start(", "port = ", "port(", "PORT\")"], 8080) }) };

            let what = if spring { "Spring Boot" } else if quarkus { "Quarkus" } else if war { "Java (Tomcat)" } else if src.iter().any(|f| f.path.ends_with(".kt")) { "Kotlin" } else { "Java" };
            let (mut s, copy) = placed(cx, base, &dir, alone, what, listens.then_some(p));

            // --- build: classes and libraries as folders, so that no "fat jar" plugin is needed
            let module = slashes(dir.strip_prefix(base).unwrap_or(&dir));
            let at = if module.is_empty() { ".".to_string() } else { module.clone() };
            let main = main.unwrap_or_default();
            let file_out = quarkus || war;
            let mut d = String::from("# Build\n");
            if plain {
                d += &format!("FROM eclipse-temurin:{v}-jdk AS build\n{copy}RUN mkdir -p /image/classes /image/lib && find . -name '*.jar' -exec cp {{}} /image/lib/ \\; && find . -name '*.java' -not -path '*/test/*' -printf '\"%p\"\\n' > /tmp/files && javac -encoding UTF-8 -cp '/image/lib/*' -d /image/classes @/tmp/files\n");
            } else if maven {
                let only = if module.is_empty() { String::new() } else { format!(" -pl {module} -am") };
                d += &format!("FROM maven:3-eclipse-temurin-{v} AS build\n{copy}");
                d += &if file_out {
                    format!("RUN mvn -B -DskipTests{only} package\n")
                } else {
                    // the development tools restart the program when a file changes: not wanted in an image
                    format!("RUN mvn -B -DskipTests{only} package dependency:copy-dependencies -DincludeScope=runtime -DexcludeArtifactIds=spring-boot-devtools -DoutputDirectory=target/image-lib && mkdir -p /image/lib {at}/target/image-lib && cp -r {at}/target/classes /image/classes && cp -r {at}/target/image-lib/. /image/lib/\n")
                };
            } else {
                let wrapper = exists(base, "gradlew") && exists(base, "gradle/wrapper/gradle-wrapper.jar");
                d += &format!("FROM {} AS build\n{copy}", if wrapper { format!("eclipse-temurin:{v}-jdk") } else { format!("gradle:jdk{v}") });
                // Windows line endings would stop the script on Linux
                let (prepare, run) = if wrapper { ("sed -i 's/\\r$//' gradlew && chmod +x gradlew && ", "./gradlew") } else { ("", "gradle") };
                let path = if module.is_empty() { ":".to_string() } else { format!(":{}:", module.replace('/', ":")) };
                // the image has one Java; the build may name another one, which Gradle would look for in vain
                let toolchain = if asked.as_deref().is_some_and(|a| a != v) { format!(" afterEvaluate {{ java.toolchain.languageVersion.set(JavaLanguageVersion.of({v})) }};") } else { String::new() };
                d += &if file_out {
                    format!("RUN {prepare}{run} --no-daemon {path}{}\n", if quarkus { "build -x test" } else if spring { "bootWar" } else { "war" })
                } else {
                    format!("RUN echo 'allprojects {{ plugins.withId(\"java\") {{{toolchain} tasks.register(\"collectForImage\", Copy) {{ duplicatesStrategy = \"exclude\"; into(\"/image\"); into(\"classes\") {{ from(sourceSets.main.output) }}; into(\"lib\") {{ from(configurations.runtimeClasspath) }} }} }} }}' > /tmp/image.gradle\nRUN {prepare}{run} --no-daemon --no-configuration-cache -I /tmp/image.gradle {path}collectForImage && mkdir -p /image/lib\n")
                };
            }
            let out = if maven { "target" } else { "build" };
            let jar = if quarkus { format!("cp -r {at}/{out}/quarkus-app /image") } else { format!("mkdir /image && cp \"$(ls {at}/{}/*.war | grep -v plain | head -n 1)\" /image/app.war", if maven { "target" } else { "build/libs" }) };
            if file_out {
                d += &format!("RUN {jar}\n");
            }

            // --- run
            if war && !spring {
                // the older API's name decides the Tomcat; from 10 on it is jakarta
                let old = src.iter().any(|f| f.text.contains("javax.servlet")) || build.contains("javax.servlet");
                let tomcat = if old { format!("9-jre{v}") } else { format!("11-jre{}", if number(&v) < Some(vec![17]) { "17" } else { &v }) };
                d += &format!("\n# Run\nFROM tomcat:{tomcat}\nRUN useradd --system app && chown -R app /usr/local/tomcat\nCOPY --from=build /image/app.war /usr/local/tomcat/webapps/ROOT.war\nUSER app\nEXPOSE {p}\n{}", bash_check(p));
            } else {
                let cmd: Vec<&str> = if quarkus { vec!["-jar", "quarkus-run.jar"] } else if war { vec!["-jar", "app.war"] } else { vec!["-cp", "classes:lib/*", &main] };
                d += &format!("\n# Run\nFROM eclipse-temurin:{v}-jre\nRUN useradd --system --create-home app\nWORKDIR /app\nRUN chown app /app\nCOPY --from=build /image ./\n{}USER app\n{}CMD {}\n", if alone { data_folders(base) } else { String::new() }, if listens { format!("EXPOSE {p}\n{}", bash_check(p)) } else { String::new() }, exec(&[&["java", "-XX:MaxRAMPercentage=75"], &cmd[..]].concat()));
            }
            s.dockerfile = d;

            // --- databases; Spring reads its settings from variables too
            s.dbs = compiled_dbs(&format!("{build}{shared}"));
            if spring {
                spring_databases(&settings, &mut e, &mut s);
            }
            if quarkus {
                s.set.push(("QUARKUS_HTTP_HOST".into(), "0.0.0.0".into()));
                if let Some(db) = s.dbs.iter().find(|d| matches!(d, Db::Postgres | Db::Mysql)) {
                    e.names.insert("QUARKUS_DATASOURCE_JDBC_URL".into());
                    e.values.insert("QUARKUS_DATASOURCE_JDBC_URL".into(), value(&settings, "quarkus.datasource.jdbc.url").filter(|u| u.starts_with("jdbc:")).unwrap_or(if *db == Db::Mysql { "jdbc:mysql://localhost/" } else { "jdbc:postgresql://localhost/" }.into()));
                    s.set.extend([("QUARKUS_DATASOURCE_USERNAME".into(), "app".into()), ("QUARKUS_DATASOURCE_PASSWORD".into(), PASSWORD.into())]);
                }
            }
            s.ignore.extend(["target", "build", ".gradle"]);
            s.env = e;
            // the variables above win over the addresses in their settings files
            if !spring && !quarkus {
                hardcoded_note(&src, &mut s);
            }
            s
        })
        .collect()
}

fn spring_databases(settings: &str, e: &mut Env, s: &mut Service) {
    let url = value(settings, "spring.datasource.url").or_else(|| after(settings, "datasource:").next().and_then(|t| value(t, "url")));
    if s.dbs.iter().any(|d| matches!(d, Db::Postgres | Db::Mysql)) {
        let jdbc = url.map(|u| u.trim_end_matches('}').split_once(":jdbc").map_or(u.clone(), |(_, r)| format!("jdbc{}", r.trim_end_matches('}')))).filter(|u| u.starts_with("jdbc:")).unwrap_or(if s.dbs.contains(&Db::Mysql) { "jdbc:mysql://localhost/" } else { "jdbc:postgresql://localhost/" }.into());
        e.names.insert("SPRING_DATASOURCE_URL".into());
        e.values.insert("SPRING_DATASOURCE_URL".into(), jdbc);
        s.set.extend([("SPRING_DATASOURCE_USERNAME".into(), "app".into()), ("SPRING_DATASOURCE_PASSWORD".into(), PASSWORD.into())]);
    }
    if s.dbs.contains(&Db::Mongo) {
        e.names.insert("SPRING_DATA_MONGODB_URI".into());
        e.values.insert("SPRING_DATA_MONGODB_URI".into(), value(settings, "spring.data.mongodb.uri").filter(|u| u.starts_with("mongodb")).unwrap_or("mongodb://localhost/".into()));
    }
    if s.dbs.contains(&Db::Redis) {
        s.set.push(("SPRING_DATA_REDIS_HOST".into(), "redis".into()));
    }
}

pub fn scala(cx: &mut Ctx, dir: &Path) -> Vec<Service> {
    let build = read(&dir.join("build.sbt")).unwrap_or_default();
    let plugins = read(&dir.join("project/plugins.sbt")).unwrap_or_default();
    let src = sources(dir, cx.others);
    let e = env(dir, &src);
    let play = plugins.contains("sbt-plugin") && plugins.contains("play");
    let Some(main) = play.then(|| "play.core.server.ProdServerStart".to_string()).or_else(|| main_class(&src)) else { return vec![] };
    let v = cx.versions.pick(&ver::JAVA, None).cycle;
    let sbt = read(&dir.join("project/build.properties")).and_then(|t| value(&t, "sbt.version")).unwrap_or("1.11.6".into());
    let listens = play || src.iter().any(|f| ["HttpServer", "akka.http", "pekko.http", "http4s", "zio.http", "cask.", "ServerSocket"].iter().any(|k| f.text.contains(k)));
    let p = if play { 9000 } else { listen_port(&e, &src, &["InetSocketAddress(", "newServerAt(\"0.0.0.0\", ", "port\"", "ServerSocket(", "port = "], 8080) };
    let mut s = Service::new(dir, if play { "Scala (Play)" } else { "Scala" }, listens.then_some(p));
    let start = if play { format!("{SECRET}exec java -Dplay.http.secret.key=\"$SECRET_KEY_BASE\" -Dpidfile.path=/dev/null -Dhttp.port={p} -cp '/app/lib/*' {main} /app") } else { String::new() };
    s.dockerfile = format!("# Build\nFROM eclipse-temurin:{v}-jdk AS build\nRUN curl -fsSL https://github.com/sbt/sbt/releases/download/v{sbt}/sbt-{sbt}.tgz | tar xz -C /opt\nWORKDIR /src\nCOPY . .\n# the program and all its libraries, as jar files\nRUN mkdir -p /image/lib && /opt/sbt/bin/sbt -batch -Dsbt.color=false \"export Runtime/fullClasspathAsJars\" > /tmp/out || {{ cat /tmp/out; exit 1; }}\nRUN grep '^/' /tmp/out | tr ':' '\\n' | sort -u | xargs -I% cp % /image/lib/\n\n# Run\nFROM eclipse-temurin:{v}-jre\nRUN useradd --system --create-home app\nWORKDIR /app\nCOPY --from=build /image ./\n{}USER app\n{}CMD {}\n", if play { "COPY conf ./conf\n" } else { "" }, if listens { format!("EXPOSE {p}\n{}", bash_check(p)) } else { String::new() }, if play { exec(&["sh", "-c", &start]) } else { exec(&["java", "-XX:MaxRAMPercentage=75", "-cp", "lib/*", &main]) });
    s.dbs = compiled_dbs(&build);
    s.ignore.extend(["**/target", ".bsp", ".metals", ".bloop"]);
    s.env = e;
    hardcoded_note(&src, &mut s);
    vec![s]
}

// ---------------------------------------------------------------- Deno, Elixir, Dart, Swift, C and C++

pub fn deno(cx: &mut Ctx, dir: &Path) -> Vec<Service> {
    let config = either(dir, &["deno.json", "deno.jsonc"]).unwrap_or_default();
    let src = sources(dir, cx.others);
    let e = env(dir, &src);
    let latest = cx.versions.pick(&ver::DENO, None).latest;
    let tag = if latest.matches('.').count() == 2 { latest } else { "latest".into() };
    let entry = first(dir, &["main.ts", "server.ts", "mod.ts", "index.ts", "app.ts", "main.tsx", "main.js", "server.js", "src/main.ts", "src/server.ts"]);
    let tasks = after(&config, "\"tasks\"").next().and_then(|t| t.split('}').next()).unwrap_or("");
    let has_start = tasks.contains("\"start\"") && !after(tasks, "\"start\"").next().is_some_and(|t| t.lines().next().unwrap_or("").contains("--watch"));
    let cmd = match entry {
        _ if has_start => vec!["deno", "task", "start"],
        Some(f) if src.iter().any(|s| s.path == f && s.text.contains("export default")) => vec!["deno", "serve", "-A", "--host", "0.0.0.0", "--port", "8000", f],
        Some(f) => vec!["deno", "run", "-A", f],
        None => return vec![],
    };
    let p = listen_port(&e, &src, &["port: ", "PORT\")", ".listen("], 8000);
    let listens = cmd[1] == "serve" || src.iter().any(|f| ["Deno.serve", ".listen(", "Deno.listen", "$fresh", "@fresh"].iter().any(|k| f.text.contains(k)));
    let mut s = Service::new(dir, "Deno", listens.then_some(p));
    s.dockerfile = format!("FROM denoland/deno:{tag}\nWORKDIR /app\nRUN chown deno:deno /app\nUSER deno\nCOPY --chown=deno:deno . .\nRUN deno install{}\n{}{}CMD {}\n", entry.map(|f| format!(" && deno cache {f}")).unwrap_or_default(), if tasks.contains("\"build\"") { "RUN deno task build\n" } else { "" }, if listens { format!("EXPOSE {p}\n{}", bash_check(p)) } else { String::new() }, exec(&cmd));
    s.dbs = compiled_dbs(&format!("{config}{}", src.iter().flat_map(|f| f.text.lines()).filter(|l| l.contains("import") || l.contains("from ")).collect::<Vec<_>>().join("\n")));
    s.env = e;
    hardcoded_note(&src, &mut s);
    vec![s]
}

pub fn elixir(cx: &mut Ctx, dir: &Path) -> Vec<Service> {
    let mix = read(&dir.join("mix.exs")).unwrap_or_default();
    let src = sources(dir, cx.others);
    let mut e = env(dir, &src);
    let wanted = after(&mix, "elixir: ").next().and_then(quoted).map(|v| (v.to_string(), "mix.exs".to_string()));
    let v = cx.versions.pick(&ver::ELIXIR, wanted).cycle;
    let phoenix = mix.contains(":phoenix");
    let listens = phoenix || ["cowboy", "bandit"].iter().any(|k| mix.contains(k));
    let p = if phoenix { e.values.get("PORT").and_then(|v| port(v)).unwrap_or(4000) } else { listen_port(&e, &src, &["port: ", "PORT\""], 4000) };
    let mut s = Service::new(dir, if phoenix { "Elixir (Phoenix)" } else { "Elixir" }, listens.then_some(p));
    let migrate = if mix.contains(":ecto_sql") && exists(dir, "priv/repo/migrations") { "mix ecto.migrate --no-compile --no-deps-check && " } else { "" };
    let start = if phoenix { format!("{SECRET}{migrate}exec mix phx.server --no-compile --no-deps-check") } else { format!("{migrate}exec mix run --no-halt --no-compile --no-deps-check") };
    s.dockerfile = format!("# Build\nFROM elixir:{v} AS build\nENV MIX_ENV=prod MIX_HOME=/opt/mix HEX_HOME=/opt/hex\nRUN mix local.hex --force && mix local.rebar --force\nWORKDIR /app\nCOPY . .\nRUN mix deps.get --only prod && mix compile{}\n\n# Run\nFROM elixir:{v}-slim\n# mix looks at packages that come from git (Phoenix has one) with git, also when it only starts the program\nRUN apt-get update && apt-get install -y --no-install-recommends git ca-certificates && rm -rf /var/lib/apt/lists/* && useradd --create-home app\nENV MIX_ENV=prod MIX_HOME=/opt/mix HEX_HOME=/opt/hex LANG=C.UTF-8\nWORKDIR /app\nCOPY --from=build /opt /opt\nCOPY --from=build --chown=app:app /app ./\nUSER app\n{}CMD {}\n", if mix.contains("assets.deploy") { " && mix assets.deploy" } else { "" }, if listens { format!("EXPOSE {p}\n{}", bash_check(p)) } else { String::new() }, exec(&["sh", "-c", &start]));
    s.dbs = [(":postgrex", Db::Postgres), (":myxql", Db::Mysql), (":mongodb", Db::Mongo), (":redix", Db::Redis)].into_iter().filter(|(n, _)| mix.contains(n)).map(|(_, d)| d).collect();
    if phoenix {
        s.set.extend([("PORT".into(), p.to_string()), ("PHX_HOST".into(), "localhost".into())]);
        if s.dbs.iter().any(|d| matches!(d, Db::Postgres | Db::Mysql)) {
            e.names.insert("DATABASE_URL".into());
        }
    }
    s.ignore.extend(["_build", "deps", "priv/static/assets"]);
    s.env = e;
    vec![s]
}

/// `None`-like (empty) for Flutter: that makes apps for phones, not a program for a container.
pub fn dart(cx: &mut Ctx, dir: &Path) -> Vec<Service> {
    let spec = read(&dir.join("pubspec.yaml")).unwrap_or_default();
    let mut files: Vec<File> = std::fs::read_dir(dir.join("bin")).into_iter().flatten().flatten().filter(|f| f.path().extension().is_some_and(|e| e == "dart")).filter_map(|f| Some(File { path: format!("bin/{}", f.file_name().to_string_lossy()), text: read(&f.path())? })).collect();
    files.sort_by_key(|f| (!["bin/server.dart", "bin/main.dart"].contains(&f.path.as_str()), f.path.clone()));
    let Some(entry) = files.first().map(|f| f.path.clone()).filter(|_| !spec.contains("sdk: flutter")) else { return vec![] };
    files.extend(sources(dir, cx.others));
    let e = env(dir, &files);
    let listens = files.iter().any(|f| ["shelf", "HttpServer", "ServerSocket"].iter().any(|k| f.text.contains(k)));
    let p = listen_port(&e, &files, &["PORT'] ?? '", "0.0.0.0', ", "anyIPv4, ", "loopbackIPv4, ", "port = "], 8080);
    let mut s = Service::new(dir, "Dart", listens.then_some(p));
    cx.versions.report.push("Dart (newest stable): vulnerabilities not checked".into());
    s.dockerfile = format!("# Build\nFROM dart:stable AS build\nWORKDIR /src\nCOPY . .\nRUN dart pub get && dart compile exe {entry} -o /server\n\n# Run\n{DEBIAN}{DEBIAN_END}COPY --from=build /server /usr/local/bin/server\n{}USER app\n{}CMD [\"server\"]\n", data_folders(dir), if listens { format!("EXPOSE {p}\n{}", bash_check(p)) } else { String::new() });
    s.dbs = [("postgres:", Db::Postgres), ("mysql", Db::Mysql), ("mongo_dart:", Db::Mongo), ("redis:", Db::Redis)].into_iter().filter(|(n, _)| spec.contains(n)).map(|(_, d)| d).collect();
    s.ignore.extend([".dart_tool", "build"]);
    s.env = e;
    vec![s]
}

pub fn swift(cx: &mut Ctx, dir: &Path) -> Vec<Service> {
    let package = read(&dir.join("Package.swift")).unwrap_or_default();
    let Some(name) = after(&package, "executableTarget(").next().and_then(|t| after(t, "name:").next()).and_then(quoted) else { return vec![] };
    let src = sources(dir, cx.others);
    let e = env(dir, &src);
    let vapor = package.contains("vapor/vapor");
    let listens = vapor || package.contains("hummingbird");
    let p = listen_port(&e, &src, &["port = ", "port: "], 8080);
    let mut s = Service::new(dir, if vapor { "Swift (Vapor)" } else { "Swift" }, listens.then_some(p));
    cx.versions.report.push("Swift (newest): vulnerabilities not checked".into());
    let port_text = p.to_string();
    let cmd = if vapor { vec!["./server", "serve", "--env", "production", "--hostname", "0.0.0.0", "--port", &port_text] } else { vec!["./server"] };
    s.dockerfile = format!("# Build\nFROM swift:latest AS build\nWORKDIR /src\nCOPY . .\nRUN swift build -c release --product {name} && mkdir /image && cp \"$(swift build -c release --show-bin-path)/{name}\" /image/server && cp -r .build/release/*.resources /image/ 2>/dev/null || true\n\n# Run\nFROM swift:slim\nRUN useradd --create-home app\nWORKDIR /app\nCOPY --from=build /image ./\n{}USER app\n{}CMD {}\n", data_folders(dir), if listens { format!("EXPOSE {p}\n{}", bash_check(p)) } else { String::new() }, exec(&cmd));
    // `|| true` is there for the optional resources: a failed build must still stop
    s.dockerfile = s.dockerfile.replace(" && cp -r .build/release/*.resources /image/ 2>/dev/null || true", "\nRUN cp -r .build/release/*.resources /image/ 2>/dev/null || true");
    s.dbs = [("postgres", Db::Postgres), ("mysql", Db::Mysql), ("mongo", Db::Mongo), ("redis", Db::Redis)].into_iter().filter(|(n, _)| package.contains(n)).map(|(_, d)| d).collect();
    s.ignore.push(".build");
    s.env = e;
    vec![s]
}

/// The C and C++ files of a project that has nothing else: (they include one with `main`).
pub fn is_c(src: &[File]) -> bool {
    src.iter().any(|f| c_file(f) && c_main(f))
}

fn c_file(f: &File) -> bool {
    [".c", ".cpp", ".cc", ".cxx"].iter().any(|e| f.path.ends_with(e))
}

fn c_main(f: &File) -> bool {
    after(&f.text, "main").zip(f.text.match_indices("main")).any(|(rest, (i, _))| rest.trim_start().starts_with('(') && f.text[..i].ends_with([' ', '\n']))
}

/// Libraries by what their headers and CMake call them.
const C_LIBS: [(&str, &str, &str); 9] = [
    ("openssl/", "libssl-dev", "-lssl -lcrypto"),
    ("curl/curl.h", "libcurl4-openssl-dev", "-lcurl"),
    ("sqlite3.h", "libsqlite3-dev", "-lsqlite3"),
    ("zlib.h", "zlib1g-dev", "-lz"),
    ("ncurses.h", "libncurses-dev", "-lncurses"),
    ("readline/", "libreadline-dev", "-lreadline"),
    ("boost/", "libboost-all-dev", ""),
    ("libpq-fe.h", "libpq-dev", "-lpq"),
    ("nlohmann/json", "nlohmann-json3-dev", ""),
];

pub fn c(cx: &mut Ctx, dir: &Path) -> Vec<Service> {
    let src = sources(dir, cx.others);
    let e = env(dir, &src);
    let cpp = src.iter().any(|f| c_file(f) && !f.path.ends_with(".c"));
    let cmake = read(&dir.join("CMakeLists.txt"));
    let make = first(dir, &["Makefile", "makefile", "GNUmakefile"]).is_some();
    let used: Vec<_> = C_LIBS.iter().filter(|(header, ..)| src.iter().any(|f| f.text.lines().any(|l| l.trim_start().starts_with("#include") && l.contains(header)))).collect();
    let listens = src.iter().any(|f| f.text.contains("listen(") && (f.text.contains("bind(") || f.text.contains("boost::asio")));
    let p = listen_port(&e, &src, &["htons(", "#define PORT ", "PORT = ", "port = "], 8080);
    let mut s = Service::new(dir, if cpp { "C++" } else { "C" }, listens.then_some(p));
    let build = if let Some(text) = &cmake {
        // `add_executable(${PROJECT_NAME} main.cpp)`
        let project = after(text, "project(").next().map(|t| t.trim_start().split([' ', ')', '\n']).next().unwrap_or("").to_string()).unwrap_or_default();
        let name = after(text, "add_executable(").map(|t| t.trim_start().split([' ', ')', '\n', '\r']).next().unwrap_or("").replace("${PROJECT_NAME}", &project).replace("${CMAKE_PROJECT_NAME}", &project)).find(|n| !n.to_ascii_lowercase().contains("test") && !n.contains('$'));
        let find = name.map_or("-perm -u+x -not -path '*/CMakeFiles/*'".to_string(), |n| format!("-perm -u+x -name '{n}'"));
        format!("RUN cmake -S . -B /build -DCMAKE_BUILD_TYPE=Release && cmake --build /build -j\"$(nproc)\"\nRUN cp \"$(find /build . -type f {find} | head -n 1)\" /server\n")
    } else if make {
        // whatever program `make` leaves behind that was not there before (a Windows .o or .exe is not taken for one)
        "RUN touch /tmp/before && sleep 1 && make -j\"$(nproc)\"\nRUN cp \"$(find . -type f -perm -u+x -newer /tmp/before -not -name '*.so*' -not -name '*.o' | head -n 1)\" /server\n".to_string()
    } else {
        // the file with `main`, and every file without one
        let main = src.iter().filter(|f| c_file(f) && c_main(f)).min_by_key(|f| (!f.path.contains("main."), f.path.matches('/').count())).map(|f| f.path.clone()).unwrap_or_default();
        let files: Vec<String> = src.iter().filter(|f| c_file(f) && (f.path == main || !c_main(f))).map(|f| format!("'{}'", f.path.replace('\'', "'\\''"))).collect();
        let flags: String = used.iter().map(|(.., l)| format!(" {l}")).collect();
        format!("RUN {} -O2 -I. -Iinclude -o /server {} -pthread -lm{}\n", if cpp { "g++" } else { "gcc" }, files.join(" "), flags.trim_end())
    };
    let packages: String = used.iter().map(|(_, p, _)| format!(" {p}")).collect();
    // same Linux on both sides, so the libraries found while building are the right ones
    s.dockerfile = format!("# Build\nFROM debian:trixie-slim AS build\nRUN apt-get update && apt-get install -y --no-install-recommends build-essential{}{packages}\nWORKDIR /src\nCOPY . .\n{build}RUN mkdir /libs && ldd /server | awk '/=> \\//{{print $3}}' | xargs -r -I% cp -L % /libs/\n\n# Run\n{DEBIAN}{DEBIAN_END}COPY --from=build /libs /usr/local/lib/server\nCOPY --from=build /server /usr/local/bin/server\nENV LD_LIBRARY_PATH=/usr/local/lib/server\n{}USER app\n{}CMD [\"server\"]\n", if cmake.is_some() { " cmake pkg-config git ca-certificates" } else { "" }, data_folders(dir), if listens { format!("EXPOSE {p}\n{}", bash_check(p)) } else { String::new() });
    cx.versions.report.push(format!("{} (Debian 13's compiler): vulnerabilities not checked", s.what));
    s.ignore.extend(["build", "cmake-build-*", "**/*.o", "**/*.obj", "**/*.exe"]);
    s.env = e;
    vec![s]
}
