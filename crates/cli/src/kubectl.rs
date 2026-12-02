//! The `kubectl` command the installers add (`skubectl` next to `sdocker`): this program under that name.
//! It runs the real, official kubectl: the one already on the PATH, or a copy it downloads once, so all of
//! kubectl works (port-forward, cp, -k, plugins). `skubectl` talks to the Sasta Docker cluster unless told otherwise.
use docker_core::registry;
use sha2::{Digest, Sha256};
use std::{
    error::Error,
    ffi::OsStr,
    fs,
    path::{Path, PathBuf},
    process::Command,
};

type Res<T = ()> = Result<T, Box<dyn Error>>;

/// The release downloaded when the computer has no kubectl (the cluster's default version).
const VERSION: &str = "v1.37.2";
/// Set for the program we start: if that turns out to be ourselves again, we stop looking on the PATH.
const GUARD: &str = "SASTA_KUBECTL";

/// `Some("kubectl" | "skubectl")` when this program was started under one of those names.
pub fn called_as(argv0: &OsStr) -> Option<&'static str> {
    let stem = Path::new(argv0).file_stem()?.to_str()?;
    ["kubectl", "skubectl"].into_iter().find(|n| stem.eq_ignore_ascii_case(n))
}

pub fn run(name: &str, args: Vec<String>) -> Res<i32> {
    let program = match std::env::var_os(GUARD).is_none().then(on_path).flatten() {
        Some(p) => p,
        None => downloaded()?,
    };
    let status = Command::new(&program).args(arguments(name, args)).env(GUARD, "1").status().map_err(|e| format!("cannot run {}: {e}", program.display()))?;
    Ok(status.code().unwrap_or(1))
}

fn arguments(name: &str, mut args: Vec<String>) -> Vec<String> {
    let chosen = args.iter().take_while(|a| *a != "--").any(|a| a == "--context" || a.starts_with("--context="));
    // a plugin (`skubectl krew ...`) wants its name first, so the flag goes after the words
    if name == "skubectl" && !chosen {
        let at = args.iter().position(|a| a == "--").unwrap_or(args.len());
        args.insert(at, "--context=sasta-docker".into());
    }
    args
}

/// Another kubectl on the PATH: not one in our own folder, which is this program again.
fn on_path() -> Option<PathBuf> {
    let me = std::env::current_exe().ok()?.canonicalize().ok()?;
    let file = format!("kubectl{}", std::env::consts::EXE_SUFFIX);
    std::env::split_paths(&std::env::var_os("PATH")?).map(|d| d.join(&file)).find(|p| is_another(p, &me))
}

fn is_another(candidate: &Path, me: &Path) -> bool {
    candidate.canonicalize().is_ok_and(|c| c.is_file() && c != me && c.parent() != me.parent())
}

fn url() -> Res<String> {
    let os = match std::env::consts::OS {
        "windows" => "windows",
        "macos" => "darwin",
        "linux" => "linux",
        other => return Err(format!("no kubectl for {other}").into()),
    };
    let arch = match std::env::consts::ARCH {
        "aarch64" => "arm64",
        "x86_64" => "amd64",
        other => return Err(format!("no kubectl for {other}").into()),
    };
    Ok(format!("https://dl.k8s.io/release/{VERSION}/bin/{os}/{arch}/kubectl{}", std::env::consts::EXE_SUFFIX))
}

fn downloaded() -> Res<PathBuf> {
    let dir = registry::data_dir().join("bin");
    let path = dir.join(format!("kubectl-{VERSION}{}", std::env::consts::EXE_SUFFIX));
    if path.is_file() {
        return Ok(path);
    }
    let url = url()?;
    eprintln!("Downloading kubectl {VERSION} from dl.k8s.io (one time, about 55 MB)...");
    fs::create_dir_all(&dir)?;
    let part = dir.join(format!("kubectl-{}.part", std::process::id()));
    let result = (|| -> Res {
        // a progress bar only for a person looking at it (it fills a log with hundreds of lines)
        let quiet = if std::io::IsTerminal::is_terminal(&std::io::stderr()) { "--progress-bar" } else { "-sS" };
        let ok = Command::new("curl").args(["-fL", quiet, "-o"]).arg(&part).arg(&url).status().map_err(|e| format!("cannot run curl: {e}"))?;
        if !ok.success() {
            return Err(format!("could not download {url}").into());
        }
        let sum = Command::new("curl").args(["-fsSL", &format!("{url}.sha256")]).output()?;
        if !sum.status.success() {
            return Err(format!("could not download {url}.sha256").into());
        }
        verify(&fs::read(&part)?, &String::from_utf8_lossy(&sum.stdout))?;
        #[cfg(unix)]
        fs::set_permissions(&part, std::os::unix::fs::PermissionsExt::from_mode(0o755))?;
        fs::rename(&part, &path)?;
        Ok(())
    })();
    let _ = fs::remove_file(&part);
    result.map(|()| path)
}

/// The published checksum is the hex SHA-256, possibly followed by a file name.
fn verify(data: &[u8], published: &str) -> Res {
    let want = published.split_whitespace().next().unwrap_or("");
    let got = format!("{:x}", Sha256::digest(data));
    if want.eq_ignore_ascii_case(&got) { Ok(()) } else { Err("the downloaded kubectl does not match its checksum: not using it".into()) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn answers_to_the_two_names_only() {
        for (path, want) in [("kubectl", Some("kubectl")), ("/usr/local/bin/skubectl", Some("skubectl")), ("KUBECTL.EXE", Some("kubectl")), ("docker.exe", None), ("sdocker", None)] {
            assert_eq!(called_as(OsStr::new(path)), want, "{path}");
        }
    }

    #[test]
    fn skubectl_picks_our_cluster_unless_one_is_named() {
        let a = |v: &[&str]| v.iter().map(|x| x.to_string()).collect::<Vec<_>>();
        assert_eq!(arguments("skubectl", a(&["get", "pods"])), a(&["get", "pods", "--context=sasta-docker"]));
        assert_eq!(arguments("skubectl", a(&["exec", "p", "--", "ls", "--context", "x"])), a(&["exec", "p", "--context=sasta-docker", "--", "ls", "--context", "x"]));
        assert_eq!(arguments("skubectl", a(&["--context=prod", "get", "pods"])), a(&["--context=prod", "get", "pods"]));
        assert_eq!(arguments("kubectl", a(&["get", "pods"])), a(&["get", "pods"]));
    }

    #[test]
    fn only_a_matching_download_is_used() {
        let sum = "2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824";
        assert!(verify(b"hello", &format!("{sum}  kubectl\n")).is_ok());
        assert!(verify(b"hellO", sum).is_err() && verify(b"hello", "").is_err());
        assert!(url().unwrap().starts_with("https://dl.k8s.io/release/v1.37.2/bin/"));
    }

    #[test]
    fn our_own_folder_is_not_another_kubectl() {
        let me = std::env::current_exe().unwrap().canonicalize().unwrap();
        assert!(!is_another(&me, &me) && !is_another(Path::new("no/such/kubectl"), &me));
    }
}
