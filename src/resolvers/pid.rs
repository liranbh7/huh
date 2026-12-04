//! Resolves a Linux PID to process information by reading /proc/<pid>/
//! files: comm, cmdline, status, cwd, exe, stat and fd/.

use std::fs;
use std::time::Duration;

use crate::resolvers::{Error, Report, Resolver};
use crate::sys::procfs::{self, StatTimes, Status};

/// Information about a running process identified by PID.
#[allow(dead_code, reason = "resolver API; not every field is printed")]
#[derive(Debug, Default)]
pub struct Info {
    pub summary: String,
    pub pid: u32,
    pub process: String,
    pub user: String,
    pub state: String,
    pub command: String,
    pub exe: String,
    pub cwd: String,
    /// Kilobytes.
    pub memory_rss: i64,
    pub cpu_percent: f64,
    /// `None` when /proc/<pid>/fd is unreadable (e.g. another user's process).
    pub fd_count: Option<usize>,
    pub started_ago: Duration,
}

/// The [`Resolver`] strategy for this module.
pub struct PidResolver;

impl Resolver for PidResolver {
    fn name(&self) -> &'static str {
        "pid"
    }

    fn resolve(&self, input: &str) -> Result<Report, Error> {
        Ok(Box::new(resolve(input)?))
    }
}

/// Looks up a process by its PID.
pub fn resolve(input: &str) -> Result<Info, Error> {
    let pid = input
        .parse::<u32>()
        .ok()
        .filter(|&p| p >= 1)
        .ok_or_else(|| format!("pid: invalid input {input:?}"))?;
    if fs::metadata(format!("/proc/{pid}")).is_err() {
        return Err(format!("pid {pid}: no such process"));
    }

    let process = procfs::read_comm(pid);
    let status = Status::read(pid);
    let times = StatTimes::read(pid);

    Ok(Info {
        summary: format!("pid {pid} — {process}"),
        pid,
        process,
        user: status.user(),
        state: status.state(),
        command: procfs::read_cmdline(pid),
        exe: procfs::read_exe(pid),
        cwd: procfs::read_cwd(pid),
        memory_rss: status.vm_rss(),
        cpu_percent: times.cpu_percent(),
        fd_count: fs::read_dir(format!("/proc/{pid}/fd"))
            .ok()
            .map(|d| d.count()),
        started_ago: times.started_ago(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn invalid_input() {
        for input in ["0", "-1", "abc", "", "1a"] {
            assert!(resolve(input).is_err(), "resolve({input:?}) should fail");
        }
    }

    #[test]
    fn nonexistent_pid() {
        assert!(resolve("2147483647").is_err());
    }

    #[test]
    fn current_process() {
        let pid = std::process::id();
        let r = resolve(&pid.to_string()).unwrap();
        assert_eq!(r.pid, pid);
        assert!(!r.process.is_empty() && r.process != "unknown");
        assert!(!r.summary.is_empty());
        assert!(!r.state.is_empty());
        assert!(r.cpu_percent >= 0.0);
        assert!(r.fd_count.is_some_and(|n| n > 0));
    }
}
