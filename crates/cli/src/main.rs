mod api;
mod catalog;
mod commands;
mod compose;
mod emulation;
mod extra;
mod format;
mod init;
mod kube_deploy;
mod kube_proxy;
mod kube_sleep;
mod kubectl;
mod kubernetes;
mod lifecycle;
mod mirror;
mod swarm;
mod try_it;
mod udp_tunnel;
mod vm;

use docker_core::cli::{self, Command};
use docker_core::platform;
use std::{error::Error, process::ExitCode};

/// `docker --help`, `docker help`, `docker run --help`, `docker --version`: print and stop.
fn help(args: &[String]) -> Option<ExitCode> {
    let flag = |a: &String| a == "--help" || a == "-h";
    let wants_help = args.first().is_some_and(|a| flag(a) || a == "help") || (args.len() >= 2 && args.len() <= 3 && args.last().is_some_and(flag));
    if args.first().is_some_and(|a| a == "--version" || a == "-v") {
        println!("Docker version {}, build sasta (compatible with Docker Engine API 1.43)", env!("CARGO_PKG_VERSION"));
        return Some(ExitCode::SUCCESS);
    }
    if !wants_help {
        return None;
    }
    let verb = args.iter().find(|a| !flag(a) && *a != "help");
    // the usage lines of that command, or everything
    let lines: Vec<&str> = cli::USAGE.lines().filter(|l| verb.is_some_and(|v| l.trim_start().starts_with(&format!("docker {v}")) || l.trim_start().starts_with('-') && v == "run")).collect();
    if lines.is_empty() {
        println!("{}", cli::USAGE);
    } else {
        println!("Usage:\n{}", lines.join("\n"));
    }
    Some(ExitCode::SUCCESS)
}

/// Commands that end with the container's own exit code.
fn exit_with(r: Result<i32, Box<dyn Error>>) -> Result<ExitCode, Box<dyn Error>> {
    r.map(|c| ExitCode::from(c as u8))
}

fn main() -> ExitCode {
    // `docker logs x | head`: die quietly when the reader goes away (Rust ignores SIGPIPE, which turns it into a panic)
    #[cfg(unix)]
    unsafe {
        libc::signal(libc::SIGPIPE, libc::SIG_DFL);
    }
    // background processes we start must not keep a caller's pipe open
    #[cfg(windows)]
    vm::keep_stdio_private();
    // apps opened from Finder or Launchpad get a bare PATH: add where Homebrew and Lima live, for `limactl`
    #[cfg(target_os = "macos")]
    {
        let path = std::env::var("PATH").unwrap_or_default();
        // SAFETY: no other thread runs yet
        unsafe { std::env::set_var("PATH", format!("{path}:/opt/homebrew/bin:/usr/local/bin:/usr/bin:/bin:/usr/sbin:/sbin")) };
    }
    // installed under the name `kubectl` (or `skubectl`) too: then this is that command
    if let Some(name) = std::env::args_os().next().and_then(|a| kubectl::called_as(&a)) {
        return match kubectl::run(name, std::env::args().skip(1).collect()) {
            Ok(code) => ExitCode::from(code as u8),
            Err(e) => {
                eprintln!("{name}: {e}");
                ExitCode::FAILURE
            }
        };
    }
    // `docker rm -f a b c`: Docker takes several names at once; run the command once for each
    let mut code = ExitCode::SUCCESS;
    for args in cli::split_multi(std::env::args().skip(1).collect()) {
        let c = run(args);
        if format!("{c:?}") != format!("{:?}", ExitCode::SUCCESS) {
            code = c;
        }
    }
    code
}

/// Start the containers a restart policy asks for, and the cluster's forwarder with them.
#[cfg(target_os = "linux")]
fn resume() -> Result<(), Box<dyn Error>> {
    let back = commands::resume()?;
    if back.iter().any(|n| n == "sasta-kubernetes") {
        kube_proxy::start()?;
    }
    Ok(())
}

/// Is this the first command since the machine started? (The kernel's boot id differs from the one noted last time.)
#[cfg(target_os = "linux")]
fn booted_again() -> bool {
    let Ok(now) = std::fs::read_to_string("/proc/sys/kernel/random/boot_id") else { return false };
    let marker = docker_core::registry::data_dir().join("boot_id");
    if std::fs::read_to_string(&marker).is_ok_and(|old| old == now) {
        return false;
    }
    let _ = std::fs::create_dir_all(docker_core::registry::data_dir());
    // a first run ever has nothing to resume; writing the marker is all it does
    std::fs::write(&marker, &now).is_ok()
}

fn run(mut args: Vec<String>) -> ExitCode {
    // `docker --native ...`: use the Windows Job Object backend instead of the Linux VM
    let native = args.first().is_some_and(|a| a == "--native");
    if native {
        args.remove(0);
        if !cfg!(windows) {
            eprintln!("docker: --native is only available on Windows");
            return ExitCode::from(2);
        }
    }
    // `docker --rootless ...`: unprivileged mode (also selected automatically for any non-root Linux user)
    if args.first().is_some_and(|a| a == "--rootless") {
        args.remove(0);
        docker_core::registry::set_rootless(true);
    }
    // install the latest release, or remove everything: this computer's programs, never forwarded into the VM
    if let Some(verb @ ("upgrade" | "uninstall")) = args.first().map(String::as_str)
        && !args.iter().any(|a| a == "--help" || a == "-h")
    {
        let r = if verb == "upgrade" { lifecycle::upgrade(&args[1..]) } else { lifecycle::uninstall(&args[1..]) };
        return match r {
            Ok(()) => ExitCode::SUCCESS,
            Err(e) => {
                eprintln!("docker: {e}");
                ExitCode::FAILURE
            }
        };
    }
    // your own image list is a file on this computer: never forwarded into the VM
    if args.first().is_some_and(|a| a == "catalog") {
        return match catalog::run(&args[1..]) {
            Ok(()) => ExitCode::SUCCESS,
            Err(e) => {
                eprintln!("docker: {e}");
                ExitCode::FAILURE
            }
        };
    }
    // runs a GitHub repository or an app of the marketplace: downloads it here, then calls `docker compose`
    if args.first().is_some_and(|a| a == "try") {
        if args.iter().any(|a| a == "--help" || a == "-h") {
            args = vec!["try".into(), "help".into()];
        }
        return match try_it::run(&args[1..]) {
            Ok(()) => ExitCode::SUCCESS,
            Err(e) => {
                eprintln!("docker: {e}");
                ExitCode::FAILURE
            }
        };
    }
    // writes a project's Dockerfiles: reads the project and the versions installed on this computer
    if args.first().is_some_and(|a| a == "init") && !args.iter().any(|a| a == "--help" || a == "-h") {
        return match init::run(&args[1..]) {
            Ok(()) => ExitCode::SUCCESS,
            Err(e) => {
                eprintln!("docker: {e}");
                ExitCode::FAILURE
            }
        };
    }
    // the local Kubernetes cluster: runs here and calls `docker` for each step (kubeconfig and files live on this computer)
    if args.first().is_some_and(|a| a == "kubernetes" || a == "kubectl") {
        // ... except the forwarder that puts services on localhost: it runs beside the engine
        let in_vm = !cfg!(target_os = "linux") && args.get(1).is_some_and(|a| a == "__proxy" || a == "__nap");
        return match if in_vm { vm::forward_args(args) } else { kubernetes::run(&args) } {
            Ok(code) => ExitCode::from(code as u8),
            Err(e) => {
                eprintln!("docker: {e}");
                ExitCode::FAILURE
            }
        };
    }
    // internal: run by Windows/macOS right after they started the VM
    #[cfg(target_os = "linux")]
    if args.first().is_some_and(|a| a == "__resume") {
        return match resume() {
            Ok(()) => ExitCode::SUCCESS,
            Err(e) => {
                eprintln!("docker: {e}");
                ExitCode::FAILURE
            }
        };
    }
    // Windows without WSL2: keep working in native mode instead of failing on every command
    let fallback = if native { None } else { vm::native_reason() };
    if let Some(code) = help(&args) {
        return code;
    }
    // the machine started again since the last command (a reboot, or the VM): bring back what has a restart policy
    // (not for `uninstall`, which would leave the files this writes behind)
    #[cfg(target_os = "linux")]
    if args.first().is_none_or(|a| a != "uninstall") && !docker_core::registry::rootless() && booted_again() {
        let _ = resume();
    }
    // commands with Docker's full set of options and `--format` (ps, images, inspect, logs, exec, info, events, ...)
    if extra::handles(&args) {
        let r = if !cfg!(target_os = "linux") && !native && fallback.is_none() { vm::forward_args(args) } else { extra::run(args) };
        return match r {
            Ok(code) => ExitCode::from(code as u8),
            Err(e) => {
                eprintln!("docker: {e}");
                ExitCode::FAILURE
            }
        };
    }
    let cmd = match cli::parse(args) {
        Ok(c) => c,
        Err(e) => {
            eprintln!("docker: {e}\n\n{}", cli::USAGE);
            return ExitCode::from(2);
        }
    };
    let ok = |r: Result<(), Box<dyn Error>>| r.map(|()| ExitCode::SUCCESS);
    let result = match cmd {
        Command::Vm(v) => ok(vm::manage(&v)),
        Command::Version => ok(commands::version()),
        // Windows and macOS run Linux containers inside the VM, unless there is none (Windows without WSL2)
        cmd if !cfg!(target_os = "linux") && !native && fallback.is_none() => exit_with(vm::forward(cmd)),
        // native Windows mode: only a folder can be "run" (as a Job Object); an image needs a Linux engine
        Command::Run(cfg) if cfg!(windows) && !std::path::Path::new(&cfg.target).is_dir() => Err(format!(
            "{:?} is an image, and images need a Linux engine (none is available: {})",
            cfg.target,
            fallback.as_deref().unwrap_or("--native was given")
        )
        .into()),
        Command::Run(mut cfg) => {
            if cfg!(target_os = "linux")
                && let Err(e) = commands::prepare_run(&mut cfg)
            {
                eprintln!("docker: {e}");
                return ExitCode::FAILURE;
            }
            exit_with(platform::run(&cfg).map_err(Into::into))
        }
        Command::Exec { id, cmd, tty } => exit_with(commands::exec(&id, &cmd, tty)),
        Command::Ps { all } => ok(commands::ps(all)),
        Command::Logs { follow, id } => ok(commands::logs(follow, &id)),
        Command::Stop { id, timeout } => ok(commands::stop(&id, timeout)),
        Command::Restart { id, timeout } => ok(commands::restart(&id, timeout)),
        Command::Start(id) => ok(commands::start(&id)),
        Command::Kill(id) => ok(commands::kill(&id)),
        Command::Update { id, mem_mb, cpu, procs } => ok(commands::update(&id, mem_mb, cpu, procs)),
        Command::Pause(id) => ok(commands::pause(&id, true)),
        Command::Unpause(id) => ok(commands::pause(&id, false)),
        Command::Wait(id) => ok(commands::wait(&id)),
        Command::Top(id) => ok(commands::top(&id)),
        Command::Rename { old, new } => ok(commands::rename(&old, &new)),
        Command::Stats { no_stream, json, ids } => ok(commands::stats(no_stream, json, &ids)),
        Command::Cp { src, dst } => ok(commands::cp(&src, &dst)),
        Command::Volume(v) => ok(commands::volume(&v)),
        Command::Network(n) => ok(commands::network(&n)),
        Command::Compose(c) => exit_with(compose::run(&c)),
        Command::Daemon { host } => ok(api::serve(host.as_deref())),
        Command::SystemDf => ok(commands::system_df()),
        Command::ContainerPrune => ok(commands::container_prune()),
        Command::Rm { force, id } => ok(commands::rm(force, &id)),
        Command::Inspect(id) => ok(commands::inspect(&id)),
        Command::Login { server, user, password } => ok(commands::login(server.as_deref(), user, password)),
        Command::Logins => ok(commands::logins()),
        Command::Logout(server) => ok(commands::logout(server.as_deref())),
        Command::Push(n) => ok(commands::push(&n)),
        Command::Tag { src, dst } => ok(commands::tag(&src, &dst)),
        Command::Build(args) => ok(commands::build(&args)),
        Command::Save { out, images } => ok(commands::save(&out, &images)),
        Command::Load { input } => ok(commands::load(&input)),
        Command::Prune => ok(commands::prune()),
        Command::Pull(n) => ok(commands::pull(&n)),
        Command::Images => ok(commands::images()),
        Command::Rmi(n) => ok(commands::rmi(&n)),
        Command::Swarm(words) => ok(swarm::run(&words)),
        Command::PullPlatform { image, platform } => ok(commands::pull_platform(&image, Some(&platform))),
        Command::Search(t) => ok(commands::search(&t)),
        Command::Emulation(w) => ok(match w.as_str() {
            "enable" => emulation::enable(),
            "disable" => emulation::disable(),
            _ => emulation::status(),
        }),
        Command::History(n) => ok(commands::history(&n)),
        Command::ImageInspect(n) => ok(commands::image_inspect(&n)),
    };
    match result {
        Ok(code) => code,
        Err(e) => {
            eprintln!("docker: {e}");
            if fallback.is_some() || native {
                eprintln!("
{}", vm::NATIVE_HINT);
            }
            ExitCode::FAILURE
        }
    }
}
