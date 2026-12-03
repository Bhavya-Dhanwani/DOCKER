//! Giving memory back while nobody uses the cluster. Beside the engine (Linux), driven by the forwarder:
//! * trim, always: after two idle minutes the nodes hand back file cache nobody reads. Nothing stops.
//! * sleep, with `--sleep-after`: the nodes are frozen and their memory moves into the kernel's compressed swap.
//!   The next connection thaws them. A sleeping cluster does nothing, so its own jobs wait too.
#![cfg_attr(not(target_os = "linux"), allow(dead_code))]

/// Remembered like the add-ons, as a volume: this prefix, then the seconds.
pub const OPTION: &str = "sasta-k8s-opt-sleep-";
const TRIM_AFTER: u64 = 120_000;
const TRIM_EVERY: u64 = 600_000;

/// `90s`, `10m`, `2h` (a bare number is minutes) -> seconds; `off` -> None.
pub fn parse(text: &str) -> Result<Option<u64>, String> {
    if text == "off" {
        return Ok(None);
    }
    let (number, unit) = match text.strip_suffix(['s', 'm', 'h']) {
        Some(n) => (n, &text[n.len()..]),
        None => (text, "m"),
    };
    let each = match unit {
        "s" => 1,
        "h" => 3600,
        _ => 60,
    };
    number.parse::<u64>().ok().and_then(|n| n.checked_mul(each)).filter(|&s| s >= 60).map(Some).ok_or_else(|| format!("--sleep-after takes a time of at least 1m (like 10m or 1h) or off, not {text:?}"))
}

#[derive(Debug, PartialEq)]
pub enum Do {
    Nothing,
    Trim,
    Sleep,
    Wake,
}

/// What to do next. All times are milliseconds on one clock.
pub struct Plan {
    active: u64,
    trimmed: Option<u64>,
    /// when we put the cluster to sleep
    pub asleep: Option<u64>,
}

impl Plan {
    pub fn new(now: u64, asleep: bool) -> Plan {
        Plan { active: now, trimmed: None, asleep: asleep.then_some(now) }
    }

    /// `open`: connections being served now. `last`: when one last opened, closed or carried a datagram.
    /// `frozen`: the first node's processes are frozen.
    pub fn step(&mut self, now: u64, open: usize, last: u64, frozen: bool, sleep_after: Option<u64>) -> Do {
        if let Some(since) = self.asleep {
            let wanted = open > 0 || last > since;
            if wanted || !frozen {
                (self.asleep, self.active) = (None, now);
                return if frozen { Do::Wake } else { Do::Nothing }; // not frozen: a command woke it
            }
            return Do::Nothing;
        }
        self.active = self.active.max(if open > 0 { now } else { last });
        let idle = now.saturating_sub(self.active);
        if frozen {
            Do::Nothing // paused by hand: leave it alone
        } else if sleep_after.is_some_and(|s| idle >= s * 1000) {
            self.asleep = Some(now);
            Do::Sleep
        } else if idle >= TRIM_AFTER && self.trimmed.is_none_or(|t| now - t >= TRIM_EVERY) {
            self.trimmed = Some(now);
            Do::Trim
        } else {
            Do::Nothing
        }
    }
}

#[cfg(target_os = "linux")]
pub use linux::*;

#[cfg(target_os = "linux")]
mod linux {
    use docker_core::{platform, registry};
    use std::{fs, path::PathBuf, time::SystemTime};

    pub fn now() -> u64 {
        SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64)
    }

    /// Exists while the cluster is asleep, so that commands and a new forwarder know.
    fn marker() -> PathBuf {
        registry::data_dir().join("kubernetes").join("asleep")
    }

    /// Touched by commands that use the cluster without a connection to a published port.
    fn used() -> PathBuf {
        registry::data_dir().join("kubernetes").join("used")
    }

    pub fn last_command() -> u64 {
        fs::metadata(used()).and_then(|m| m.modified()).ok().and_then(|t| t.duration_since(SystemTime::UNIX_EPOCH).ok()).map_or(0, |d| d.as_millis() as u64)
    }

    /// The running nodes' ids, the first node first.
    fn nodes() -> Vec<String> {
        let mut v: Vec<_> = registry::list().into_iter().filter(|e| e.running()).filter_map(|e| Some((crate::kubernetes::node_number(e.name.as_deref()?)?, e.id))).collect();
        v.sort();
        v.into_iter().map(|(_, id)| id).collect()
    }

    pub fn sleep_after() -> Option<u64> {
        docker_core::volumes::list().iter().find_map(|v| v.name.strip_prefix(super::OPTION)?.parse().ok())
    }

    pub fn asleep() -> bool {
        marker().exists() && nodes().first().is_some_and(|id| platform::frozen(id))
    }

    pub fn trim() {
        for id in nodes() {
            platform::reclaim(&id, platform::idle_file_cache(&id), false);
        }
    }

    pub fn sleep() {
        let _ = fs::write(marker(), "");
        let ids = nodes();
        for id in &ids {
            let _ = platform::freeze(id, true);
        }
        // compressed memory instead of disk: what is swapped out stays quick to get back
        let _ = fs::write("/sys/module/zswap/parameters/enabled", "Y");
        for _ in 0..3 {
            for id in &ids {
                platform::reclaim(id, platform::memory(id), true);
            }
        }
        // free pages in one piece go back to the host (WSL, Lima) sooner
        let _ = fs::write("/proc/sys/vm/compact_memory", "1");
    }

    /// Thaw if we froze it; either way note that the cluster is being used.
    pub fn wake() {
        let _ = fs::write(used(), "");
        if marker().exists() {
            for id in nodes() {
                let _ = platform::freeze(&id, false);
            }
            let _ = fs::remove_file(marker());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn times() {
        assert_eq!([parse("90s"), parse("10m"), parse("2h"), parse("5"), parse("off")], [Ok(Some(90)), Ok(Some(600)), Ok(Some(7200)), Ok(Some(300)), Ok(None)]);
        for bad in ["30s", "0", "", "m", "1d", "-5m", "99999999999999999999h"] {
            assert!(parse(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn trims_when_idle_sleeps_only_if_asked_and_wakes_for_a_connection() {
        let s = 1000;
        let mut p = Plan::new(0, false);
        assert_eq!(p.step(100 * s, 0, 0, false, None), Do::Nothing);
        assert_eq!(p.step(120 * s, 0, 0, false, None), Do::Trim);
        assert_eq!(p.step(500 * s, 0, 0, false, None), Do::Nothing, "not again so soon");
        assert_eq!(p.step(720 * s, 0, 0, false, None), Do::Trim);
        // an open connection (kubectl logs -f) keeps it awake, however old
        assert_eq!(p.step(2000 * s, 1, 0, false, Some(600)), Do::Nothing);
        assert_eq!(p.step(2599 * s, 0, 0, false, Some(600)), Do::Trim);
        assert_eq!(p.step(2600 * s, 0, 0, false, Some(600)), Do::Sleep);
        assert_eq!(p.step(2700 * s, 0, 2000 * s, true, Some(600)), Do::Nothing);
        assert_eq!(p.step(2800 * s, 1, 2800 * s, true, Some(600)), Do::Wake);
        assert_eq!(p.step(2801 * s, 0, 2800 * s, false, Some(600)), Do::Nothing);
        // a request that has already closed again still wakes it
        assert_eq!(p.step(3500 * s, 0, 2800 * s, false, Some(600)), Do::Sleep);
        assert_eq!(p.step(3600 * s, 0, 3599 * s, true, Some(600)), Do::Wake);
        // woken by a command; paused by hand
        assert_eq!(p.step(4300 * s, 0, 0, false, Some(600)), Do::Sleep);
        assert_eq!(p.step(4301 * s, 0, 0, false, Some(600)), Do::Nothing);
        assert_eq!(p.asleep, None);
        assert_eq!(p.step(9000 * s, 0, 0, true, Some(600)), Do::Nothing);
    }
}
