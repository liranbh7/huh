//! Shared helpers for reading Linux /proc and /etc files.
//!
//! Functions return empty/zero/`None` values on read errors rather than
//! propagating them: a missing field is skipped in the output, not fatal.

use std::collections::HashMap;
use std::fs;
use std::time::Duration;

/// USER_HZ, standard on Linux.
const CLK_TCK: f64 = 100.0;

/// Iterates over the numeric entries in /proc (one per process).
pub fn pids() -> impl Iterator<Item = u32> {
    fs::read_dir("/proc")
        .into_iter()
        .flatten()
        .filter_map(|e| e.ok()?.file_name().to_str()?.parse().ok())
}

/// Finds a numeric ID in field 2 of a colon-separated file (e.g. /etc/passwd
/// or /etc/group) and returns the name in field 0. Falls back to returning
/// `id` unchanged when the file cannot be read or the ID is absent.
pub fn lookup_id_file(path: &str, id: &str) -> String {
    let Ok(data) = fs::read_to_string(path) else {
        return id.to_string();
    };
    data.lines()
        .map(|line| line.splitn(4, ':').collect::<Vec<_>>())
        .find(|parts| parts.len() >= 3 && parts[2] == id)
        .map_or_else(|| id.to_string(), |parts| parts[0].to_string())
}

/// Returns the process name from /proc/<pid>/comm, or "unknown".
pub fn read_comm(pid: u32) -> String {
    fs::read_to_string(format!("/proc/{pid}/comm"))
        .map_or_else(|_| "unknown".to_string(), |s| s.trim().to_string())
}

/// Parsed /proc/<pid>/status: field name → raw trimmed value
/// (e.g. "Uid" → "1000\t1000\t1000\t1000").
pub struct Status(HashMap<String, String>);

impl Status {
    /// Reads /proc/<pid>/status once. Returns an empty status on error.
    pub fn read(pid: u32) -> Self {
        let data = fs::read_to_string(format!("/proc/{pid}/status")).unwrap_or_default();
        Self::parse(&data)
    }

    pub fn parse(data: &str) -> Self {
        Status(
            data.lines()
                .filter_map(|line| line.split_once(':'))
                .map(|(k, v)| (k.to_string(), v.trim().to_string()))
                .collect(),
        )
    }

    fn fields(&self, key: &str) -> Vec<&str> {
        self.0
            .get(key)
            .map(|v| v.split_whitespace().collect())
            .unwrap_or_default()
    }

    /// The username owning the process (real UID).
    pub fn user(&self) -> String {
        match self.fields("Uid").first() {
            Some(uid) => lookup_id_file("/etc/passwd", uid),
            None => String::new(),
        }
    }

    /// The human-readable state name, e.g. "sleeping".
    pub fn state(&self) -> String {
        let fields = self.fields("State");
        if fields.len() < 2 {
            return String::new();
        }
        fields[1..]
            .join(" ")
            .trim_matches(|c| c == '(' || c == ')')
            .to_string()
    }

    /// The resident set size in kilobytes.
    pub fn vm_rss(&self) -> i64 {
        self.fields("VmRSS")
            .first()
            .and_then(|kb| kb.parse().ok())
            .unwrap_or(0)
    }
}

/// Returns the command line from /proc/<pid>/cmdline with NUL bytes replaced
/// by spaces.
pub fn read_cmdline(pid: u32) -> String {
    fs::read(format!("/proc/{pid}/cmdline"))
        .map(|data| {
            String::from_utf8_lossy(&data)
                .replace('\0', " ")
                .trim()
                .to_string()
        })
        .unwrap_or_default()
}

fn read_link(path: &str) -> Option<String> {
    fs::read_link(path)
        .ok()
        .map(|p| p.to_string_lossy().into_owned())
}

/// Returns the executable path from /proc/<pid>/exe.
pub fn read_exe(pid: u32) -> String {
    read_link(&format!("/proc/{pid}/exe")).unwrap_or_default()
}

/// Returns the working directory from /proc/<pid>/cwd, replacing the home
/// directory prefix with "~".
pub fn read_cwd(pid: u32) -> String {
    let Some(link) = read_link(&format!("/proc/{pid}/cwd")) else {
        return String::new();
    };
    match std::env::var("HOME") {
        Ok(home) if !home.is_empty() && link.starts_with(&home) => {
            format!("~{}", &link[home.len()..])
        }
        _ => link,
    }
}

/// Reads /proc/<pid>/stat and returns the whitespace-separated fields after
/// the process name "(comm)". Indices: [0]=state, [11]=utime, [12]=stime,
/// [19]=starttime (ticks since boot).
pub fn stat_fields(pid: u32) -> Option<Vec<String>> {
    let data = fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    let end = data.rfind(')')?;
    Some(
        data[end + 1..]
            .split_whitespace()
            .map(str::to_string)
            .collect(),
    )
}

/// Returns the system uptime in seconds from /proc/uptime.
pub fn uptime() -> Option<f64> {
    fs::read_to_string("/proc/uptime")
        .ok()?
        .split_whitespace()
        .next()?
        .parse()
        .ok()
}

/// Process timing derived from /proc/<pid>/stat and /proc/uptime.
pub struct StatTimes {
    fields: Vec<String>,
    uptime: f64,
}

impl StatTimes {
    pub fn read(pid: u32) -> Self {
        StatTimes {
            fields: stat_fields(pid).unwrap_or_default(),
            uptime: uptime().unwrap_or(0.0),
        }
    }

    fn ticks(&self, i: usize) -> Option<u64> {
        if self.fields.len() < 20 {
            return None;
        }
        self.fields[i].parse().ok()
    }

    /// Seconds since the process started, or `None` if unknown.
    fn elapsed(&self) -> Option<f64> {
        Some(self.uptime - self.ticks(19)? as f64 / CLK_TCK)
    }

    /// How long ago the process started. Zero if unknown.
    pub fn started_ago(&self) -> Duration {
        match self.elapsed() {
            Some(secs) if secs > 0.0 => Duration::from_secs_f64(secs),
            _ => Duration::ZERO,
        }
    }

    /// Lifetime-average CPU usage as a percentage. Zero if unknown.
    pub fn cpu_percent(&self) -> f64 {
        let (Some(utime), Some(stime), Some(elapsed)) =
            (self.ticks(11), self.ticks(12), self.elapsed())
        else {
            return 0.0;
        };
        if elapsed <= 0.0 {
            return 0.0;
        }
        (utime + stime) as f64 / CLK_TCK / elapsed * 100.0
    }
}

/// Iterates over the link targets of /proc/<pid>/fd/*.
pub fn fd_links(pid: u32) -> impl Iterator<Item = String> {
    fs::read_dir(format!("/proc/{pid}/fd"))
        .into_iter()
        .flatten()
        .filter_map(|e| {
            Some(
                fs::read_link(e.ok()?.path())
                    .ok()?
                    .to_string_lossy()
                    .into_owned(),
            )
        })
}

/// Walks /proc/*/fd to find the PID that owns the given socket inode.
pub fn inode_to_pid(inode: u64) -> Option<u32> {
    let target = format!("socket:[{inode}]");
    pids().find(|&pid| fd_links(pid).any(|link| link == target))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn status_parse() {
        let s = Status::parse(
            "Name:\tbash\nState:\tS (sleeping)\nUid:\t0\t0\t0\t0\nVmRSS:\t   2048 kB\n",
        );
        assert_eq!(s.state(), "sleeping");
        assert_eq!(s.vm_rss(), 2048);
        assert_eq!(s.user(), "root");
    }

    #[test]
    fn status_missing_fields() {
        let s = Status::parse("");
        assert_eq!(s.state(), "");
        assert_eq!(s.vm_rss(), 0);
        assert_eq!(s.user(), "");
    }

    #[test]
    fn lookup_id_file_fallback() {
        assert_eq!(lookup_id_file("/etc/passwd", "0"), "root");
        assert_eq!(lookup_id_file("/nonexistent", "42"), "42");
        assert_eq!(
            lookup_id_file("/etc/passwd", "4294967294123"),
            "4294967294123"
        );
    }

    #[test]
    fn current_process() {
        let pid = std::process::id();
        assert_ne!(read_comm(pid), "unknown");
        assert!(!read_exe(pid).is_empty());
        assert!(!read_cmdline(pid).is_empty());
        assert!(!Status::read(pid).state().is_empty());
        assert!(fd_links(pid).count() > 0);
    }

    #[test]
    fn nonexistent_process() {
        let pid = u32::MAX;
        assert_eq!(read_comm(pid), "unknown");
        assert_eq!(read_exe(pid), "");
        assert!(stat_fields(pid).is_none());
        let t = StatTimes::read(pid);
        assert_eq!(t.cpu_percent(), 0.0);
        assert_eq!(t.started_ago(), Duration::ZERO);
    }

    #[test]
    fn pid1_started_ago() {
        if fs::metadata("/proc/1").is_err() {
            return;
        }
        assert!(StatTimes::read(1).started_ago() > Duration::ZERO);
        assert!(StatTimes::read(1).cpu_percent() >= 0.0);
    }
}
