//! Windows/macOS: forward commands to the hidden Linux VM and manage that VM.
use docker_core::{
    cli::{Command, VmCommand},
    registry,
    vm::{parse_wsl_list, Driver},
};
use docker_image::{Reference, Store};
use std::{error::Error, fs, path::{Path, PathBuf}, process::{Command as Proc, Stdio}};

type Res<T = ()> = Result<T, Box<dyn Error>>;

/// Why there is no Linux VM to forward to, if that is the case. Windows without WSL2 then runs in native
/// mode (Job Objects) instead of failing. `SASTA_ENGINE=native|vm` forces the choice; `SASTA_NO_WSL=1`
/// pretends WSL is not installed (used by the tests).
pub fn native_reason() -> Option<String> {
    static REASON: std::sync::OnceLock<Option<String>> = std::sync::OnceLock::new();
    REASON.get_or_init(detect_native_reason).clone()
}

fn detect_native_reason() -> Option<String> {
    if !cfg!(windows) {
        return None;
    }
    match std::env::var("SASTA_ENGINE").ok().as_deref() {
        Some("native") => return Some("SASTA_ENGINE=native".into()),
        Some("vm") => return None,
        _ => {}
    }
    if std::env::var_os("SASTA_NO_WSL").is_some() {
        return Some("WSL2 is not installed (SASTA_NO_WSL)".into());
    }
    let out = Proc::new("wsl.exe").args(["-l", "-q"]).stdin(Stdio::null()).output();
    let (spawned, ok, text) = match &out {
        Ok(o) => (true, o.status.success(), parse_wsl_text(&[o.stdout.as_slice(), o.stderr.as_slice()].concat())),
        Err(_) => (false, false, String::new()),
    };
    docker_core::vm::wsl_missing(spawned, ok, &text).then(|| "WSL2 is not installed".into())
}

/// wsl.exe prints UTF-16LE; decode it for matching.
fn parse_wsl_text(bytes: &[u8]) -> String {
    if bytes.contains(&0) {
        let units: Vec<u16> = bytes.as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).collect();
        String::from_utf16_lossy(&units)
    } else {
        String::from_utf8_lossy(bytes).into_owned()
    }
}

/// The friendly hint printed after an error when running without a Linux engine.
pub const NATIVE_HINT: &str = "Linux images need a Linux engine, which on Windows is WSL2: run `wsl --install` (as administrator, then restart) and `docker vm init`.\n\
                               Without it only native Windows mode works: `docker run <folder> <program> [args]` runs a program under a Job Object with memory/CPU limits, and ps/logs/stop/rm/stats manage those.";

fn driver(name: Option<&str>) -> Res<Driver> {
    Driver::detect(name).ok_or_else(|| "this OS runs containers natively: no VM needed".into())
}

fn proc(argv: &[String]) -> Proc {
    let mut c = Proc::new(&argv[0]);
    c.args(&argv[1..]);
    c
}

fn wsl_names(args: &[&str]) -> Vec<String> {
    Proc::new("wsl.exe").args(args).output().map(|o| parse_wsl_list(&o.stdout)).unwrap_or_default()
}

fn has(list: &[String], name: &str) -> bool {
    list.iter().any(|n| n.eq_ignore_ascii_case(name))
}

/// Make sure the VM exists, is running (and stays running after this command ends) and has this version's engine.
fn ensure_up(d: &Driver) -> Res {
    // The app starts several commands at once, and each would start a stopped VM: on a first run all but one
    // failed. Commands share the lock while the VM runs; starting, setting up and stopping it take it alone.
    let lock = vm_lock()?;
    lock.lock_shared()?;
    if !is_running(d) {
        lock.unlock()?;
        lock.lock()?;
    }
    boot(d)?; // looks again: another command may have started it while we waited
    update_engine(d);
    Ok(())
}

/// Which engine version we put into which VM: a note on this side, so a command needs no extra trip into the VM.
fn engine_note() -> PathBuf {
    registry::data_dir().join("vm-engine")
}

/// Is the engine in VM `name` older than `ours`, going by the note (`<vm> <version>`)? No note: an older version set it up.
fn engine_is_old(note: &str, name: &str, ours: &str) -> bool {
    match note.trim().rsplit_once(' ') {
        Some((vm, v)) if vm == name => crate::lifecycle::newer(ours, v),
        _ => true,
    }
}

/// The engine in the VM is a copy, which installing a new version of this program leaves behind: replace an older one.
fn update_engine(d: &Driver) {
    let ours = env!("CARGO_PKG_VERSION");
    // another engine path is a test's business, and a build without the Linux engine has nothing to offer
    if std::env::var_os("RUST_DOCKER_VM_BIN").is_some() || !engine_is_old(&fs::read_to_string(engine_note()).unwrap_or_default(), d.name(), ours) {
        return;
    }
    let Ok(bin) = linux_binary() else { return };
    if let Err(e) = install_engine(d, &bin) {
        eprintln!("warning: the engine in the VM could not be updated to {ours} ({e}); run `docker vm init`");
    }
}

/// Copy the Linux engine into the VM: beside the old one, then renamed over it, because a running container's
/// supervisor is this program and Linux refuses to overwrite a program that is running. The app starts several
/// commands at once, hence a name of its own for each copy.
fn install_engine(d: &Driver, bin: &Path) -> Res {
    let out = proc(&d.shell_argv(&install_script())).stdin(fs::File::open(bin)?).output()?;
    if !out.status.success() {
        return Err(String::from_utf8_lossy(&out.stderr).trim().to_string().into());
    }
    note_engine(d)
}

fn install_script() -> String {
    let (vm_bin, new) = (Driver::vm_bin(), format!("{}.new{}", Driver::vm_bin(), std::process::id()));
    format!("mkdir -p \"$(dirname {vm_bin})\" && cat > {new} && chmod 755 {new} && mv -f {new} {vm_bin}")
}

fn note_engine(d: &Driver) -> Res {
    fs::create_dir_all(registry::data_dir())?;
    Ok(fs::write(engine_note(), format!("{} {}", d.name(), env!("CARGO_PKG_VERSION")))?)
}

/// Unlocked when the file is dropped (or the process ends).
fn vm_lock() -> Res<fs::File> {
    fs::create_dir_all(registry::data_dir())?;
    Ok(fs::File::create(registry::data_dir().join("vm.lock"))?)
}

/// Lima says "Running" before a start has finished, hence this is only asked under the lock.
fn is_running(d: &Driver) -> bool {
    match d {
        Driver::Wsl { distro } => has(&wsl_names(&["-l", "--running", "-q"]), distro),
        Driver::Lima { instance } => Proc::new("limactl").args(["list", "--format", "{{.Status}}", instance]).output().is_ok_and(|o| String::from_utf8_lossy(&o.stdout).trim() == "Running"),
    }
}

fn boot(d: &Driver) -> Res {
    match d {
        Driver::Wsl { distro } => {
            if has(&wsl_names(&["-l", "--running", "-q"]), distro) {
                return Ok(());
            }
            if !has(&wsl_names(&["-l", "-q"]), distro) {
                return Err(format!("the Linux VM {distro:?} does not exist yet: run `docker vm init`").into());
            }
            // A WSL VM shuts down when idle, which would kill detached containers: park a hidden `sleep` in it.
            let mut keepalive = proc(&d.run_argv("sleep", &["2147483647".into()], &[]));
            keepalive.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
            #[cfg(windows)]
            std::os::windows::process::CommandExt::creation_flags(&mut keepalive, 0x0800_0000); // CREATE_NO_WINDOW
            keepalive.spawn().map_err(|e| format!("cannot start wsl.exe: {e}"))?;
            resume(d);
            Ok(())
        }
        Driver::Lima { instance } => {
            let out = Proc::new("limactl").args(["list", "--format", "{{.Status}}", instance]).output().map_err(|e| format!("limactl not found ({e}); `docker vm init` installs Lima and sets up the VM"))?;
            match String::from_utf8_lossy(&out.stdout).trim() {
                "Running" => ssh_ready(d, instance),
                "" => Err(format!("the Linux VM {instance:?} does not exist yet: run `docker vm init`").into()),
                _ => {
                    run_ok(&["limactl", "start", instance])?;
                    ssh_ready(d, instance)?;
                    resume(d);
                    Ok(())
                }
            }
        }
    }
}

/// Lima reaches its VM over ssh. Every `limactl shell` that finds no shared ssh connection opens its own, and
/// the GUI starts several at once: sshd drops some of them ("kex_exchange_identification: Connection reset by
/// peer"), as it does while the VM is still booting. So, while there is no shared connection yet, open one with a
/// harmless `true`, retrying on ssh's own failure (exit 255); the real command then rides on it.
fn ssh_ready(d: &Driver, instance: &str) -> Res {
    let home = std::env::var_os("LIMA_HOME").map(PathBuf::from).unwrap_or_else(|| std::env::home_dir().unwrap_or_default().join(".lima"));
    if home.join(instance).join("ssh.sock").exists() {
        return Ok(());
    }
    let mut last = String::new();
    for i in 0..20 {
        let out = proc(&d.run_argv("true", &[], &[])).stdin(Stdio::null()).output().map_err(|e| format!("cannot run limactl: {e}"))?;
        if out.status.code() != Some(255) {
            return Ok(());
        }
        last = String::from_utf8_lossy(&out.stderr).trim().to_string();
        std::thread::sleep(std::time::Duration::from_millis(250 + 100 * i));
    }
    Err(format!("the Linux VM {instance:?} does not answer over ssh: {last}
Try `docker vm stop` and `docker vm start`").into())
}

/// The VM just started: bring back the containers that have a restart policy (an older engine in the VM
/// does not know the command, hence nothing is reported).
fn resume(d: &Driver) {
    start_udp_relay(); // for a cluster that comes back; with none it ends by itself
    let _ = proc(&d.docker_argv(&["__resume".into()])).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status();
}

/// Windows and macOS: start the process that carries the cluster's UDP services to this computer (a second one
/// notices the first and leaves; it ends by itself a minute after the cluster is gone). It runs from a copy of this
/// program, so that an update can replace the original.
pub fn start_udp_relay() {
    if cfg!(target_os = "linux") {
        return;
    }
    let dir = registry::data_dir().join("bin");
    let copy = dir.join(format!("sasta-udp-relay{}", std::env::consts::EXE_SUFFIX));
    let Ok(me) = std::env::current_exe() else { return };
    let _ = fs::create_dir_all(&dir);
    let _ = fs::copy(me, &copy); // fails while an earlier relay runs from it: that one will do
    let mut c = Proc::new(&copy);
    c.args(["kubernetes", "__udp-relay"]).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    #[cfg(windows)]
    std::os::windows::process::CommandExt::creation_flags(&mut c, 0x0800_0000); // CREATE_NO_WINDOW
    let _ = c.spawn();
}

/// Windows hands every inheritable handle to every child, including the pipe a caller (`$x = docker ps`, a CI step,
/// ...) is reading our output from; a background child (even a grandchild) that keeps it open makes the caller wait
/// for end-of-output forever. So our own std handles are made non-inheritable once, at startup: a child that is to
/// use them still can, because std passes it a duplicate of its own.
#[cfg(windows)]
pub fn keep_stdio_private() {
    use windows_sys::Win32::{
        Foundation::{SetHandleInformation, HANDLE_FLAG_INHERIT},
        System::Console::{GetStdHandle, STD_ERROR_HANDLE, STD_INPUT_HANDLE, STD_OUTPUT_HANDLE},
    };
    for h in [STD_INPUT_HANDLE, STD_OUTPUT_HANDLE, STD_ERROR_HANDLE] {
        unsafe { SetHandleInformation(GetStdHandle(h), HANDLE_FLAG_INHERIT, 0) }; // invalid handles just fail
    }
}

fn run_ok(argv: &[&str]) -> Res {
    let argv: Vec<String> = argv.iter().map(|s| s.to_string()).collect();
    let status = proc(&argv).status().map_err(|e| format!("cannot run {}: {e}", argv[0]))?;
    if status.success() { Ok(()) } else { Err(format!("`{}` failed ({status})", argv.join(" ")).into()) }
}

/// Run `cmd` in the VM and return its exit code.
pub fn forward(cmd: Command) -> Res<i32> {
    let d = driver(None)?;
    let cmd = d.translate(cmd)?;
    ensure_up(&d)?;
    let argv = d.docker_argv(&cmd.to_args());
    let mut p = proc(&argv);
    if matches!(d, Driver::Wsl { .. }) {
        p.env("WSLENV", wslenv(std::env::vars().map(|(k, _)| k), std::env::var("WSLENV").ok().as_deref()));
    }
    let status = p.status().map_err(|e| format!("cannot run {}: {e}", argv[0]))?;
    trim_if_heavy(&d, &cmd.to_args());
    Ok(status.code().unwrap_or(1))
}

/// Commands that read or write a lot of image data: afterwards the VM's file cache is mostly dead weight.
fn is_heavy(args: &[String]) -> bool {
    let mut w = args.iter().map(String::as_str).filter(|a| !a.starts_with('-'));
    let first = match w.next() {
        Some("image" | "container") => w.next(),
        Some("compose") => w.next().filter(|c| matches!(*c, "build" | "pull" | "up" | "push")).map(|_| "pull"),
        other => other,
    };
    matches!(first, Some("pull" | "build" | "buildx" | "load" | "import" | "save" | "commit" | "push" | "export"))
}

/// Give the VM's file cache back: WSL2 and Lima keep it as host RAM (a pull left the idle VM at about 1 GB, 0.6 GB after dropping it).
/// Costs a moment when the same files are read again; the files themselves stay.
fn trim_if_heavy(d: &Driver, args: &[String]) {
    if is_heavy(args) {
        let _ = proc(&d.shell_argv("sync; echo 1 > /proc/sys/vm/drop_caches")).stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).status();
    }
}

/// Forward raw arguments (the commands `extra` handles) into the VM, translating the host paths of the options that take one.
pub fn forward_args(args: Vec<String>) -> Res<i32> {
    let d = driver(None)?;
    let args = translate_raw(&d, args)?;
    ensure_up(&d)?;
    let argv = d.docker_argv(&args);
    let mut p = proc(&argv);
    if matches!(d, Driver::Wsl { .. }) {
        p.env("WSLENV", wslenv(std::env::vars().map(|(k, _)| k), std::env::var("WSLENV").ok().as_deref()));
    }
    let status = p.status().map_err(|e| format!("cannot run {}: {e}", argv[0]))?;
    trim_if_heavy(&d, &args);
    Ok(status.code().unwrap_or(1))
}

/// `-v C:\data:/data`, `--env-file x.env`, `-o out.tar` (export), `import file.tar`: the VM sees these files under another path.
fn translate_raw(d: &Driver, mut a: Vec<String>) -> Res<Vec<String>> {
    let importing = a.first().is_some_and(|w| w == "import") || (a.len() > 1 && a[0] == "image" && a[1] == "import");
    let mut i = 0;
    let mut first_positional_done = !importing;
    // `docker exec ctr cmd -o wide`: what follows the container's name belongs to the command
    let exec = a.iter().position(|w| w == "exec").filter(|&p| p == 0 || (p == 1 && a[0] == "container"));
    while i < a.len() {
        if exec.is_some_and(|p| i > p && !a[i].starts_with('-') && !matches!(a[i - 1].as_str(), "-e" | "--env" | "-w" | "--workdir" | "-u" | "--user" | "--env-file" | "--detach-keys")) {
            break;
        }
        match a[i].as_str() {
            "-v" | "--volume" if i + 1 < a.len() => {
                if let Ok(v) = docker_core::cli::Volume::parse(&a[i + 1])
                    && !v.is_named()
                {
                    a[i + 1] = docker_core::cli::Volume { host: d.path(&v.host)?, ..v }.to_arg();
                }
                i += 1;
            }
            "--env-file" | "-o" | "--output" if i + 1 < a.len() => {
                a[i + 1] = d.path(&a[i + 1])?;
                i += 1;
            }
            x if !first_positional_done && !x.starts_with('-') && x != "image" && x != "import" => {
                if std::path::Path::new(x).is_file() {
                    a[i] = d.path(x)?;
                }
                first_positional_done = true;
            }
            _ => {}
        }
        i += 1;
    }
    Ok(a)
}

/// Windows variables the forwarded command gets to see (`${TOKEN}` in a compose file, `docker run -e TOKEN`),
/// like Docker on Windows. System variables that mean something else on Linux stay behind.
fn wslenv(names: impl Iterator<Item = String>, existing: Option<&str>) -> String {
    // the engine itself reads some of these (LOCALAPPDATA picks its image store, XDG_*/DOCKER_* its settings)
    const SKIP: [&str; 36] = [
        "PATH", "PATHEXT", "HOME", "USER", "SHELL", "PWD", "TMPDIR", "TEMP", "TMP", "LANG", "TERM", "HOSTNAME", "WSLENV", "OS",
        "LOCALAPPDATA", "APPDATA", "USERPROFILE", "PROGRAMDATA", "PROGRAMFILES", "COMMONPROGRAMFILES", "SYSTEMROOT", "SYSTEMDRIVE", "WINDIR",
        "COMPUTERNAME", "USERNAME", "USERDOMAIN", "HOMEDRIVE", "HOMEPATH", "LOGONSERVER", "COMSPEC", "ALLUSERSPROFILE", "PUBLIC",
        "SESSIONNAME", "DRIVERDATA", "ONEDRIVE", "PSMODULEPATH",
    ];
    // RUST_DOCKER_*: the data folder of this side (the installer sets it); inside the VM it would be a Windows path read as a relative one
    const SKIP_PREFIX: [&str; 7] = ["XDG_", "DOCKER_", "RUST_DOCKER_", "SASTA_", "PROCESSOR_", "NUMBER_OF_", "ONEDRIVE"];
    let ok = |n: &str| n.chars().next().is_some_and(|c| c.is_ascii_alphabetic() || c == '_') && n.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
    let mut list: Vec<String> = existing.map(|e| e.split(':').filter(|s| !s.is_empty()).map(String::from).collect()).unwrap_or_default();
    for n in names {
        let up = n.to_ascii_uppercase();
        let system = SKIP.contains(&up.as_str()) || SKIP_PREFIX.iter().any(|p| up.starts_with(p)) || up.starts_with("PROGRAMFILES") || up.starts_with("COMMONPROGRAMFILES") || up.starts_with("USERDOMAIN");
        if ok(&n) && !system && !list.contains(&n) {
            list.push(n);
        }
    }
    list.join(":")
}

#[cfg(test)]
mod exec_tests {
    use super::{Driver, translate_raw};

    #[test]
    fn options_of_the_executed_command_stay_untouched() {
        let d = Driver::Wsl { distro: "x".into() };
        let a: Vec<String> = ["exec", "-i", "-e", "A=1", "k", "kubectl", "get", "pods", "-o", "wide", "-v", "a:b"].map(String::from).into();
        assert_eq!(translate_raw(&d, a.clone()).unwrap(), a);
    }
}

#[cfg(test)]
mod engine_tests {
    use super::engine_is_old;

    #[test]
    fn only_an_older_engine_is_replaced() {
        assert!(engine_is_old("", "rust-docker", "0.2.1")); // set up by a version that left no note
        assert!(engine_is_old("rust-docker 0.2.0", "rust-docker", "0.2.1"));
        assert!(engine_is_old("other 0.2.1", "rust-docker", "0.2.1"));
        assert!(!engine_is_old("rust-docker 0.2.1\n", "rust-docker", "0.2.1"));
        assert!(!engine_is_old("rust-docker 0.3.0", "rust-docker", "0.2.1")); // never back to an older one
    }
}

#[cfg(test)]
mod heavy_tests {
    use super::is_heavy;

    #[test]
    fn only_image_data_commands_trim() {
        let h = |s: &str| is_heavy(&s.split(' ').map(String::from).collect::<Vec<_>>());
        assert!(h("pull alpine") && h("image pull -q alpine") && h("build -t x .") && h("compose up -d") && h("load -i a.tar"));
        assert!(!h("ps -a") && !h("run alpine true") && !h("compose ps") && !h("logs web"));
    }
}

#[cfg(test)]
mod wslenv_tests {
    use super::wslenv;

    #[test]
    fn forwards_user_variables_but_not_system_ones() {
        let names = ["ACCESS_TOKEN", "Path", "ProgramFiles(x86)", "HOME", "A1", "RUST_DOCKER_HOME", "RUST_DOCKER_VM_HOME"].map(String::from);
        assert_eq!(wslenv(names.into_iter(), Some("X:Y")), "X:Y:ACCESS_TOKEN:A1");
    }
}

/// First line of the VM's `docker version`, if the VM is up.
pub fn vm_version() -> Option<String> {
    let d = Driver::detect(None)?;
    ensure_up(&d).ok()?;
    let out = proc(&d.docker_argv(&["version".into()])).output().ok()?;
    out.status.success().then(|| String::from_utf8_lossy(&out.stdout).lines().next().unwrap_or("").trim().to_string())
}

pub fn manage(v: &VmCommand) -> Res {
    if let Some(reason) = native_reason() {
        return match v {
            // only a WSL that is really missing (not SASTA_ENGINE=native or the tests' SASTA_NO_WSL)
            VmCommand::Init { dry_run: false, .. } if reason == "WSL2 is not installed" => install_wsl(),
            VmCommand::Status => {
                println!("VM:      none ({reason})");
                println!("engine:  native Windows mode (Job Objects); Linux images need WSL2");
                println!("
{NATIVE_HINT}");
                Ok(())
            }
            _ => Err(format!("there is no Linux VM to manage: {reason}

{NATIVE_HINT}").into()),
        };
    }
    match v {
        VmCommand::Init { distro, use_existing, dry_run } => init(&driver(distro.as_deref())?, *use_existing, *dry_run),
        VmCommand::Start => {
            let d = driver(None)?;
            ensure_up(&d)?;
            println!("VM {:?} is running", d.name());
            Ok(())
        }
        VmCommand::Stop => {
            let d = driver(None)?;
            let lock = vm_lock()?;
            lock.lock()?; // a start in progress finishes first
            match d {
                Driver::Wsl { distro } => run_ok(&["wsl.exe", "--terminate", &distro]),
                Driver::Lima { instance } => run_ok(&["limactl", "stop", &instance]),
            }
        }
        VmCommand::Status => status(),
    }
}

/// Windows without WSL2: switch it on. Windows asks for administrator rights and needs a restart afterwards.
fn install_wsl() -> Res {
    println!("-> WSL2 is not installed: installing it (Windows asks for administrator rights)");
    let s = crate::lifecycle::windows_powershell().args(["-NoProfile", "-Command", "Start-Process wsl.exe -ArgumentList '--install','--no-distribution' -Verb RunAs -Wait"]).status().map_err(|e| format!("cannot start PowerShell: {e}"))?;
    if !s.success() {
        return Err(format!("installing WSL2 failed ({s})").into());
    }
    Err("WSL2 is installed now: restart Windows, then run `docker vm init` again (or press Set up in the app)".into())
}

/// macOS: Lima runs the VM. Install it when it is missing: with Homebrew if there is one, else its own release into /usr/local.
fn ensure_lima(dry: bool) -> Res {
    let works = |p: &str| Proc::new(p).arg("--version").stdout(Stdio::null()).stderr(Stdio::null()).status().is_ok_and(|s| s.success());
    if works("limactl") || dry {
        return Ok(());
    }
    if works("brew") {
        println!("-> installing Lima with Homebrew");
        return run_ok(&["brew", "install", "lima"]);
    }
    println!("-> installing Lima from its GitHub release into /usr/local (asks for your password)");
    let arch = if std::env::consts::ARCH == "aarch64" { "arm64" } else { "x86_64" };
    crate::lifecycle::as_root(&format!(
        "set -e; v=$(curl -fsSIL -o /dev/null -w '%{{url_effective}}' https://github.com/lima-vm/lima/releases/latest); v=${{v##*/v}}; \
         mkdir -p /usr/local; curl -fsSL https://github.com/lima-vm/lima/releases/download/v$v/lima-$v-Darwin-{arch}.tar.gz | tar -xz -C /usr/local"
    ))
}

fn status() -> Res {
    let d = driver(None)?;
    let (kind, state) = match &d {
        Driver::Wsl { distro } => (
            "WSL2 distribution",
            if has(&wsl_names(&["-l", "--running", "-q"]), distro) {
                "running"
            } else if has(&wsl_names(&["-l", "-q"]), distro) {
                "stopped"
            } else {
                "not created (run `docker vm init`)"
            },
        ),
        Driver::Lima { .. } => ("Lima instance", "see `limactl list`"),
    };
    println!("VM:      {kind} {:?}\nstate:   {state}", d.name());
    println!("engine:  {}", vm_version().unwrap_or_else(|| "not reachable".into()));
    Ok(())
}

/// The Linux `docker` binary to install into the VM: `docker-linux-<arch>` next to this executable.
fn linux_binary() -> Res<PathBuf> {
    if let Some(p) = std::env::var_os("RUST_DOCKER_LINUX_BIN") {
        return Ok(p.into());
    }
    let arch = match std::env::consts::ARCH {
        "aarch64" => "aarch64",
        "x86_64" => "x86_64",
        other => return Err(format!("unsupported CPU {other}").into()),
    };
    let exe = crate::lifecycle::real_exe()?;
    let p = exe.with_file_name(format!("docker-linux-{arch}"));
    // inside Sasta Docker.app it is a resource: Contents/MacOS/docker, Contents/Resources/docker-linux-<arch>
    let resource = exe.with_file_name(format!("../Resources/docker-linux-{arch}"));
    if p.is_file() {
        Ok(p)
    } else if resource.is_file() {
        Ok(resource)
    } else {
        Err(format!("{} not found: build it with scripts\\build.ps1 (or set RUST_DOCKER_LINUX_BIN)", p.display()).into())
    }
}

/// Run (or, with `--dry-run`, just print) one setup step.
fn step(dry: bool, what: &str, argv: &[String], stdin: Option<&Path>) -> Res {
    println!("-> {what}");
    println!("   {}", argv.join(" "));
    if dry {
        return Ok(());
    }
    let mut c = proc(argv);
    if let Some(f) = stdin {
        c.stdin(fs::File::open(f)?);
    }
    let status = c.status().map_err(|e| format!("cannot run {}: {e}", argv[0]))?;
    if status.success() { Ok(()) } else { Err(format!("step failed: {what} ({status})").into()) }
}

fn init(d: &Driver, use_existing: bool, dry: bool) -> Res {
    let bin = linux_binary()?;
    let s = |x: &str| x.to_string();
    let mut fresh = false;
    // the app's commands wait until the VM is set up
    let lock = if dry { None } else { Some(vm_lock()?) };
    if let Some(l) = &lock {
        l.lock()?;
    }

    match d {
        Driver::Wsl { distro } => {
            if !has(&wsl_names(&["-l", "-q"]), distro) {
                if use_existing {
                    return Err(format!("no WSL distribution named {distro:?} (drop --use-existing to create one)").into());
                }
                // The VM's root filesystem is Alpine's: pulled with our own image code, imported as a distro.
                let store = Store::open(registry::data_dir().join("store"));
                let r = Reference::parse("alpine")?;
                println!("-> downloading the Alpine root filesystem");
                let blob = if dry {
                    PathBuf::from("<alpine-rootfs.tar.gz>")
                } else {
                    let meta = docker_image::pull(&store, &r, &mut |l| println!("   {l}"))?;
                    store.blob_path(&meta.layers[0].digest)?
                };
                let dir = registry::data_dir().join("vm").join(distro);
                if !dry {
                    fs::create_dir_all(&dir)?;
                }
                step(dry, "create the VM", &[s("wsl.exe"), s("--import"), distro.clone(), dir.to_string_lossy().into_owned(), blob.to_string_lossy().into_owned(), s("--version"), s("2")], None)?;
                fresh = true;
            }
        }
        Driver::Lima { instance } => {
            ensure_lima(dry)?;
            let out = Proc::new("limactl").args(["list", "-q"]).output().map_err(|e| format!("limactl not found ({e}); `docker vm init` installs Lima and sets up the VM"))?;
            // Lima's default takes up to 4 GB of RAM and starts its own containerd, which our engine does not use.
            // More room (Kubernetes, big builds): `limactl stop rust-docker && limactl edit rust-docker --memory 4`
            let limits = [s("--memory=1.5"), s("--cpus=2"), s("--containerd=none")];
            if !String::from_utf8_lossy(&out.stdout).lines().any(|l| l.trim() == instance) {
                let create = [s("limactl"), s("create"), format!("--name={instance}"), s("--tty=false")];
                step(dry, "create the VM", &[&create[..], &limits, &[s("template://default")]].concat(), None)?;
            } else {
                // a VM made by an older version: give it the same limits (Lima edits only a stopped VM)
                let state = Proc::new("limactl").args(["list", "--format", "{{.Status}}", instance]).output()?;
                if String::from_utf8_lossy(&state.stdout).trim() == "Running" {
                    println!("-> the VM is running; to apply the memory limit: docker vm stop, then docker vm init again");
                } else {
                    step(dry, "limit the VM's memory", &[&[s("limactl"), s("edit"), instance.clone(), s("--tty=false")][..], &limits].concat(), None)?;
                }
            }
            step(dry, "start the VM", &[s("limactl"), s("start"), instance.clone()], None)?;
        }
    }

    step(dry, "install the Linux docker engine in the VM", &d.shell_argv(&install_script()), Some(&bin))?;
    if !dry {
        note_engine(d)?;
    }
    if fresh {
        // Alpine's root filesystem has no curl; `docker pull` needs it inside the VM.
        let apk = d.shell_argv("apk add --no-cache curl ca-certificates");
        if let Err(e) = step(dry, "install curl in the VM (needs internet)", &apk, None) {
            eprintln!("warning: {e}\n         `docker pull` needs curl inside the VM; run: wsl -d {} -u root -- apk add curl", d.name());
        }
    }
    drop(lock); // vm_version takes it again
    if !dry {
        // the steps above may have started a stopped VM: later commands find it running and would not look
        resume(d);
        println!("engine: {}", vm_version().unwrap_or_else(|| "installed, but not answering yet".into()));
        println!("Done. Try: docker pull alpine && docker run alpine echo hello");
    }
    Ok(())
}
