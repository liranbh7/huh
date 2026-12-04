//! Resolves a running process name to its PIDs, executable, systemd service
//! status and listening TCP ports.

use std::collections::{BTreeSet, HashMap};
use std::fs;

use crate::resolvers::{Error, Report, Resolver};
use crate::sys::exec;
use crate::sys::procfs::{self, Status};
use crate::sys::sockets::socket_rows;

/// One running process with the given comm name.
#[allow(dead_code, reason = "resolver API; not every field is printed")]
#[derive(Debug)]
pub struct Instance {
    pub pid: u32,
    pub user: String,
    pub state: String,
    pub command: String,
    pub exe: String,
}

/// Aggregated information about all processes sharing a name.
#[allow(dead_code, reason = "resolver API; not every field is printed")]
#[derive(Debug)]
pub struct Info {
    pub summary: String,
    pub name: String,
    /// Canonical exe path, taken from the first instance.
    pub exe: String,
    /// "name.service [active, running]" or "".
    pub service: String,
    /// All running instances, sorted by PID.
    pub instances: Vec<Instance>,
    /// TCP ports the group is listening on, sorted.
    pub ports: Vec<u16>,
    /// Suggested journalctl command when a service is found.
    pub logs_cmd: String,
}

/// The [`Resolver`] strategy for this module.
pub struct ProcessNameResolver;

impl Resolver for ProcessNameResolver {
    fn name(&self) -> &'static str {
        "process"
    }

    fn resolve(&self, input: &str) -> Result<Report, Error> {
        Ok(Box::new(resolve(input)?))
    }
}

/// Finds all running processes named `input` and returns aggregated info.
pub fn resolve(input: &str) -> Result<Info, Error> {
    let instances = find_instances(input);
    if instances.is_empty() {
        return Err(format!("processname: no running process named {input:?}"));
    }

    let pids: Vec<u32> = instances.iter().map(|i| i.pid).collect();
    let service = systemd_service(input);
    Ok(Info {
        summary: format!("process {input} ({} instance(s))", instances.len()),
        name: input.to_string(),
        exe: instances[0].exe.clone(),
        logs_cmd: logs_command(&service),
        service,
        ports: pid_listening_ports(&pids),
        instances,
    })
}

/// Returns all running processes whose comm matches `name`, sorted by PID.
/// Tries `pgrep` first for speed and falls back to a /proc walk.
fn find_instances(name: &str) -> Vec<Instance> {
    if name.is_empty() {
        return Vec::new();
    }
    let pids = pids_from_pgrep(name).unwrap_or_else(|| pids_from_proc(name));
    let mut instances: Vec<Instance> = pids
        .into_iter()
        .map(|pid| {
            let status = Status::read(pid);
            Instance {
                pid,
                user: status.user(),
                state: status.state(),
                command: procfs::read_cmdline(pid),
                exe: procfs::read_exe(pid),
            }
        })
        .collect();
    instances.sort_by_key(|i| i.pid);
    instances
}

/// Runs `pgrep -x <name>`. Returns `None` when pgrep is unavailable or fails.
fn pids_from_pgrep(name: &str) -> Option<Vec<u32>> {
    let out = exec::run_ok("pgrep", &["-x", "--", name])?;
    Some(out.lines().filter_map(|l| l.trim().parse().ok()).collect())
}

/// Walks /proc/*/comm to find PIDs whose comm matches `name`.
fn pids_from_proc(name: &str) -> Vec<u32> {
    procfs::pids()
        .filter(|pid| {
            fs::read_to_string(format!("/proc/{pid}/comm")).is_ok_and(|c| c.trim() == name)
        })
        .collect()
}

fn pid_listening_ports(pids: &[u32]) -> Vec<u16> {
    let inode_ports = listening_inode_ports();
    let ports: BTreeSet<u16> = pids
        .iter()
        .flat_map(|&pid| procfs::fd_links(pid))
        .filter_map(|link| {
            let inode = link.strip_prefix("socket:[")?.strip_suffix(']')?;
            inode_ports.get(&inode.parse().ok()?).copied()
        })
        .collect();
    ports.into_iter().collect()
}

fn listening_inode_ports() -> HashMap<u64, u16> {
    let mut m = HashMap::new();
    for path in ["/proc/net/tcp", "/proc/net/tcp6"] {
        if let Ok(data) = fs::read_to_string(path) {
            parse_listening(&data, &mut m);
        }
    }
    m
}

/// Adds inode → port entries for every socket in TCP_LISTEN state.
fn parse_listening(data: &str, m: &mut HashMap<u64, u16>) {
    for row in socket_rows(data).filter(|r| r.is_listening()) {
        if let (Ok(port), Ok(inode)) = (u16::from_str_radix(row.port, 16), row.inode.parse()) {
            m.insert(inode, port);
        }
    }
}

fn systemd_service(name: &str) -> String {
    let unit = format!("{name}.service");
    let Some(out) = exec::run_ok(
        "systemctl",
        &[
            "show",
            "--no-page",
            &unit,
            "--property=Id,ActiveState,SubState",
        ],
    ) else {
        return String::new();
    };

    let (mut id, mut active, mut sub) = ("", "", "");
    for (key, value) in out.lines().filter_map(|l| l.split_once('=')) {
        match key {
            "Id" => id = value.trim(),
            "ActiveState" => active = value.trim(),
            "SubState" => sub = value.trim(),
            _ => {}
        }
    }
    if id.is_empty() || active.is_empty() || active == "inactive" {
        return String::new();
    }
    format!("{id} [{active}, {sub}]")
}

fn logs_command(service: &str) -> String {
    service
        .split_whitespace()
        .next()
        .map(|unit| format!("journalctl -u {unit}"))
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn not_found() {
        assert!(resolve("this-process-does-not-exist-zzz").is_err());
    }

    #[test]
    fn empty_input() {
        assert!(resolve("").is_err());
    }

    #[test]
    fn current_process() {
        let pid = std::process::id();
        let name = procfs::read_comm(pid);
        let r = resolve(&name).unwrap();
        assert_eq!(r.name, name);
        assert!(!r.summary.is_empty());

        let inst = r
            .instances
            .iter()
            .find(|i| i.pid == pid)
            .expect("current PID should be among the instances");
        assert!(!inst.state.is_empty());
        assert!(!inst.exe.is_empty());
        assert!(r.instances.windows(2).all(|w| w[0].pid < w[1].pid));
    }

    #[test]
    fn parse_listening_only_listen_state() {
        let input = "  sl  local_address rem_address   st tx_queue rx_queue tr tm->when retrnsmt   uid  timeout inode
   0: 0100007F:1F90 00000000:0000 0A 00000000:00000000 00:00000000 00000000  1000        0 99999 1 0000000000000000 100 0 0 10 0
   1: 0100007F:1F91 0100007F:C350 01 00000000:00000000 00:00000000 00000000  1000        0 88888 1 0000000000000000 20 4 24 10 -1
";
        let mut m = HashMap::new();
        parse_listening(input, &mut m);
        assert_eq!(m.get(&99999), Some(&0x1F90));
        assert!(!m.contains_key(&88888));
    }

    #[test]
    fn logs_command_cases() {
        assert_eq!(
            logs_command("nginx.service [active, running]"),
            "journalctl -u nginx.service"
        );
        assert_eq!(logs_command(""), "");
    }
}
