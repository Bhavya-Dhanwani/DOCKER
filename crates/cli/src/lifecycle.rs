//! `docker upgrade` (install the latest release) and `docker uninstall` (remove the programs, the Linux VM and all data).
//! The desktop app's Update and Uninstall buttons run these.
use docker_core::{registry, vm::Driver};
use std::{
    error::Error,
    fs,
    io::{BufRead, IsTerminal, Write},
    path::{Path, PathBuf},
    process::{Command as Proc, Stdio},
};

type Res<T = ()> = Result<T, Box<dyn Error>>;

const REPO: &str = "Bhavya-Dhanwani/DOCKER";
/// install.sh holds the one copy of the uninstall steps for Linux and macOS
const INSTALL_SH: &str = include_str!("../../../install.sh");

/// The newest released version (`0.1.4`), read from where GitHub's "latest release" link points.
pub fn latest() -> Res<String> {
    let null = if cfg!(windows) { "NUL" } else { "/dev/null" };
    let url = format!("https://github.com/{REPO}/releases/latest");
    let out = Proc::new("curl").args(["-fsSIL", "-o", null, "-w", "%{url_effective}", &url]).stdin(Stdio::null()).output().map_err(|e| format!("cannot run curl: {e}"))?;
    if !out.status.success() {
        return Err(format!("cannot reach GitHub: {}", String::from_utf8_lossy(&out.stderr).trim()).into());
    }
    let url = String::from_utf8_lossy(&out.stdout).into_owned();
    tag_version(&url).ok_or_else(|| format!("no release found at {url}").into())
}

/// `https://github.com/o/r/releases/tag/v0.1.4` -> `0.1.4`
fn tag_version(url: &str) -> Option<String> {
    let (_, tag) = url.trim().rsplit_once("/tag/")?;
    let v = tag.trim_start_matches('v');
    v.starts_with(|c: char| c.is_ascii_digit()).then(|| v.to_string())
}

/// Is `a` a later version than `b`? (`0.1.10` > `0.1.9`)
fn newer(a: &str, b: &str) -> bool {
    let parts = |v: &str| v.split(['.', '-']).map(|p| p.parse::<u64>().unwrap_or(0)).collect::<Vec<_>>();
    parts(a) > parts(b)
}

/// `sdocker` when installed under that name (the programs then live in a folder of their own), else `docker`.
fn command_name() -> &'static str {
    let exe = std::env::current_exe().unwrap_or_default();
    let p = exe.to_string_lossy();
    if p.contains("/lib/sasta-docker/") || exe.parent().is_some_and(|d| d.ends_with("cmd")) { "sdocker" } else { "docker" }
}

/// Run `script` with `sh` as root: directly when we are root, with sudo in a terminal, otherwise (the desktop app)
/// through the system's own password dialog.
pub fn as_root(script: &str) -> Res {
    #[cfg(unix)]
    let root = unsafe { libc::geteuid() } == 0;
    #[cfg(not(unix))]
    let root = false;
    let mut c = if root {
        Proc::new("sh")
    } else if std::io::stdin().is_terminal() {
        let mut c = Proc::new("sudo");
        c.arg("sh");
        c
    } else if cfg!(target_os = "macos") {
        let mut c = Proc::new("osascript");
        // the script goes in as an argument, so nothing needs quoting for AppleScript
        c.args(["-e", "on run argv", "-e", "do shell script (item 1 of argv) with administrator privileges", "-e", "end run", script]);
        return status(&mut c, "the administrator step");
    } else {
        let mut c = Proc::new("pkexec");
        c.arg("sh");
        c
    };
    c.args(["-c", script]);
    status(&mut c, "the administrator step")
}

fn status(c: &mut Proc, what: &str) -> Res {
    let s = c.status().map_err(|e| format!("{what}: cannot start {:?}: {e}", c.get_program()))?;
    if s.success() { Ok(()) } else { Err(format!("{what} failed ({s})").into()) }
}

fn quote(p: &Path) -> String {
    format!("'{}'", p.to_string_lossy().replace('\'', r"'\''"))
}

/// `docker upgrade [--check]`
pub fn upgrade(args: &[String]) -> Res {
    let latest = latest()?;
    let current = env!("CARGO_PKG_VERSION");
    if args.iter().any(|a| a == "--check") {
        // one line the app reads: the newer version, or nothing
        if newer(&latest, current) {
            println!("{latest}");
        }
        return Ok(());
    }
    if !newer(&latest, current) {
        println!("Sasta Docker {current} is the latest version");
        return Ok(());
    }
    println!("Updating Sasta Docker {current} -> {latest} ...");
    let name = command_name();
    if cfg!(windows) {
        // the installer replaces docker.exe and docker-gui.exe, which cannot happen while they run: start it and leave
        let script = format!("$env:SASTA_CMD='{name}'; irm https://raw.githubusercontent.com/{REPO}/main/install.ps1 | iex");
        Proc::new("powershell").args(["-NoProfile", "-ExecutionPolicy", "Bypass", "-Command", &script]).spawn().map_err(|e| format!("cannot start PowerShell: {e}"))?;
        println!("The installer is starting; close Sasta Docker so it can replace the programs.");
        return Ok(());
    }
    as_root(&format!("curl -fsSL https://raw.githubusercontent.com/{REPO}/main/install.sh | SASTA_CMD={name} sh"))?;
    if cfg!(target_os = "macos") {
        // the engine inside the VM is a copy: give it the new one too
        let new = std::env::current_exe()?;
        status(Proc::new(new).args(["vm", "init"]), "updating the engine in the VM")?;
    }
    println!("Updated to {latest}. Reopen the desktop app to use the new version.");
    Ok(())
}

/// What the engine keeps in a data folder the user picked (anything else in there is theirs and stays).
const OURS: [&str; 19] = [
    "api-meta", "bin", "boot_id", "cgroups", "containers", "events.jsonl", "kubernetes", "logs", "networks", "resume.lock", "run", "scratch", "store", "swarm", "tmp", "vm", "volumes", "auth.json", "groups.json",
];

/// Delete a data folder: all of it when it carries our name, only our entries when the user picked it.
fn remove_data(dir: &Path) {
    if !dir.exists() {
        return;
    }
    let name = dir.file_name().map(|n| n.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
    let result = if name == "rust-docker" || name == "sasta-docker" {
        fs::remove_dir_all(dir)
    } else {
        for e in OURS {
            let p = dir.join(e);
            let _ = if p.is_dir() { fs::remove_dir_all(&p) } else { fs::remove_file(&p) };
        }
        fs::remove_dir(dir) // only if nothing else is left
    };
    match result {
        Ok(()) => println!("removed {}", dir.display()),
        Err(e) if dir.exists() => eprintln!("warning: could not remove all of {}: {e}", dir.display()),
        Err(_) => {}
    }
}

/// The Windows uninstaller sits in the install folder (one level up from `cmd\` with the sdocker choice).
fn windows_uninstaller() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    exe.ancestors().skip(1).take(2).map(|d| d.join("unins000.exe")).find(|p| p.is_file())
}

/// `docker uninstall [--yes]`: the programs, the Linux VM, every image, container and volume, and our kubeconfig entry.
pub fn uninstall(args: &[String]) -> Res {
    let yes = args.iter().any(|a| a == "--yes" || a == "-y");
    let data_only = args.iter().any(|a| a == "--data-only"); // the root half on Linux
    if !yes {
        eprint!("This removes Sasta Docker, its Linux VM and every image, container and volume. Type yes to go on: ");
        std::io::stderr().flush()?;
        let mut answer = String::new();
        std::io::stdin().lock().read_line(&mut answer)?;
        if answer.trim() != "yes" {
            return Err("nothing was removed".into());
        }
    }
    let _ = crate::kubernetes::forget_kubeconfig();
    let me = std::env::current_exe()?;
    let quiet = |c: &mut Proc| c.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status().is_ok_and(|s| s.success());
    match Driver::detect(None) {
        Some(Driver::Lima { instance }) => {
            if quiet(Proc::new("limactl").args(["delete", "--force", &instance])) {
                println!("removed the Linux VM {instance:?}");
            }
        }
        Some(Driver::Wsl { distro }) => {
            if quiet(Proc::new("wsl.exe").args(["--unregister", &distro])) {
                println!("removed the Linux VM {distro:?}");
            }
        }
        None => {
            // Linux: the containers run here; stop them before their files go
            let ids = Proc::new(&me).args(["ps", "-aq"]).stdin(Stdio::null()).output().map(|o| String::from_utf8_lossy(&o.stdout).into_owned()).unwrap_or_default();
            for id in ids.split_whitespace() {
                quiet(Proc::new(&me).args(["rm", "-f", id]));
            }
        }
    }
    // the UDP relay runs from a copy in the data folder
    if cfg!(windows) {
        quiet(Proc::new("taskkill").args(["/F", "/IM", "sasta-udp-relay.exe"]));
    } else if cfg!(target_os = "macos") {
        quiet(Proc::new("pkill").args(["-f", "sasta-udp-relay"]));
    }
    remove_data(&registry::data_dir());
    if let Some(groups) = std::env::var_os(if cfg!(windows) { "LOCALAPPDATA" } else { "HOME" }) {
        let base = PathBuf::from(groups);
        remove_data(&if cfg!(windows) { base.join("sasta-docker") } else { base.join(".local/share/sasta-docker") });
    }
    if data_only {
        return Ok(());
    }
    if cfg!(windows) {
        let un = windows_uninstaller().ok_or("the uninstaller was not found: remove Sasta Docker in Settings -> Apps")?;
        Proc::new(un).args(["/VERYSILENT", "/SUPPRESSMSGBOXES", "/NORESTART"]).spawn()?;
        println!("The programs are being removed.");
        return Ok(());
    }
    let script = std::env::temp_dir().join(format!("sasta-uninstall-{}.sh", std::process::id()));
    fs::write(&script, INSTALL_SH)?;
    // Linux: root's own images and containers too (the engine keeps them apart from a user's)
    let root_data = if cfg!(target_os = "linux") { format!("{} uninstall --yes --data-only; ", quote(&me)) } else { String::new() };
    let r = as_root(&format!("{root_data}sh {} --uninstall", quote(&script)));
    let _ = fs::remove_file(&script);
    r
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_compare_as_numbers() {
        assert_eq!(tag_version("https://github.com/o/r/releases/tag/v0.1.10\n").as_deref(), Some("0.1.10"));
        assert_eq!(tag_version("https://github.com/o/r/releases"), None);
        assert!(newer("0.1.10", "0.1.9") && newer("1.0.0", "0.9.9") && !newer("0.1.3", "0.1.3") && !newer("0.1.2", "0.1.3"));
    }

    #[test]
    fn a_picked_data_folder_keeps_what_is_not_ours() {
        let dir = std::env::temp_dir().join(format!("sasta-rm-test-{}", std::process::id()));
        fs::create_dir_all(dir.join("store/x")).unwrap();
        fs::write(dir.join("mine.txt"), "keep").unwrap();
        remove_data(&dir);
        assert!(!dir.join("store").exists() && dir.join("mine.txt").exists());
        fs::remove_dir_all(&dir).unwrap();
    }
}
