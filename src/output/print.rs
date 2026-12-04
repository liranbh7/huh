//! Human-readable rendering of resolver results, as `Display` impls.

use std::fmt::{self, Display, Formatter};
use std::time::Duration;

use super::format::{self, Row};
use crate::resolvers::net::{ip, port};
use crate::resolvers::{binary, device, pid, processname};
use crate::sys::libc;

impl Display for pid::Info {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        let rows = [
            Row::new("Process", &self.process),
            Row::new("User", &self.user),
            Row::new("State", &self.state),
            Row::new("Command", &self.command),
            Row::new("Exe", &self.exe),
            Row::new("CWD", &self.cwd),
            Row::new("Memory", fmt_memory(self.memory_rss)),
            Row::new("CPU", fmt_cpu(self.cpu_percent)),
            Row::new(
                "FDs",
                self.fd_count.map(|n| n.to_string()).unwrap_or_default(),
            ),
            Row::new("Started", fmt_started(self.started_ago)),
        ];
        format::render(f, &format!("PID {}", self.pid), &rows)
    }
}

impl Display for port::Info {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        let title = if self.protocol.is_empty() {
            format!("PORT {}", self.port)
        } else {
            format!("PORT {}/{}", self.port, self.protocol)
        };
        let rows = [
            Row::new("Service", self.service_name),
            Row::new("Process", format!("{} (pid {})", self.process, self.pid)),
            Row::new("User", &self.user),
            Row::new("Command", &self.command),
            Row::new("CWD", &self.cwd),
            Row::new("Started", fmt_started(self.started_ago)),
        ];
        format::render(f, &title, &rows)
    }
}

impl Display for device::Info {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        let title = format!("{} {}", device_title_prefix(self.file_type), self.path);

        let type_label = if self.model.is_empty() {
            self.file_type.to_string()
        } else {
            format!("{} ({})", self.file_type, self.model)
        };
        let size = if !self.block_size.is_empty() {
            self.block_size.clone()
        } else if self.size > 0 {
            format::bytes(self.size)
        } else {
            String::new()
        };

        let rows = [
            Row::new("Type", type_label),
            Row::new("Size", size),
            Row::new("Mode", format::permissions(self.mode)),
            Row::new("Owner", fmt_owner(&self.owner, &self.group)),
            Row::new("Modified", fmt_modified(self.modified)),
            Row::new("Target", &self.symlink),
            Row::new("Mounts", &self.mounts),
            Row::new("Mount", &self.mount_point),
            Row::new("Device", &self.device),
            Row::new("Filesystem", &self.filesystem),
            Row::new("SMART", &self.smart),
        ];
        format::render(f, &title, &rows)
    }
}

impl Display for binary::Info {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        let rows = [
            Row::new("Path", &self.path),
            Row::new("Description", &self.description),
            Row::new("Size", format::bytes(self.size)),
            Row::new("Mode", format::permissions(self.mode)),
            Row::new("Owner", fmt_owner(&self.owner, &self.group)),
            Row::new("Libs", fmt_libs(self.linked_libs.as_deref())),
        ];
        format::render(f, &format!("BINARY {}", self.name), &rows)
    }
}

impl Display for processname::Info {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        let pids: Vec<String> = self.instances.iter().map(|i| i.pid.to_string()).collect();
        let ports: Vec<String> = self.ports.iter().map(|p| format!(":{p}")).collect();

        let title = if self.instances.len() > 1 {
            format!("PROCESS {} ({} instances)", self.name, self.instances.len())
        } else {
            format!("PROCESS {}", self.name)
        };
        let rows = [
            Row::new("Exe", &self.exe),
            Row::new("Service", &self.service),
            Row::new("PIDs", pids.join(", ")),
            Row::new("Ports", ports.join(", ")),
            Row::new("Logs", &self.logs_cmd),
        ];
        format::render(f, &title, &rows)
    }
}

impl Display for ip::Info {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        let rows = [
            Row::new("Kind", self.kind),
            Row::new("Version", format!("IPv{}", self.version)),
            Row::new("Hostname", &self.hostname),
            Row::new("Interface", &self.interface),
            Row::new("Listeners", fmt_listeners(&self.listeners)),
            Row::new("Routes", fmt_routes(&self.routes)),
        ];
        format::render(f, &format!("IP {}", self.ip), &rows)
    }
}

fn fmt_listeners(listeners: &[ip::Listener]) -> String {
    listeners
        .iter()
        .map(|l| format!(":{} {} (pid {})", l.port, l.process, l.pid))
        .collect::<Vec<_>>()
        .join(", ")
}

fn fmt_routes(routes: &[ip::Route]) -> String {
    routes
        .iter()
        .map(|r| {
            if r.gateway.is_empty() {
                format!("{} direct ({})", r.network, r.interface)
            } else {
                format!("{} via {} ({})", r.network, r.gateway, r.interface)
            }
        })
        .collect::<Vec<_>>()
        .join(", ")
}

fn fmt_libs(libs: Option<&[String]>) -> String {
    match libs {
        None => String::new(),
        Some([]) => "static".to_string(),
        Some(libs) => libs.join(", "),
    }
}

fn device_title_prefix(file_type: &str) -> &'static str {
    match file_type {
        "file" => "FILE",
        "directory" => "DIR",
        "block device" | "char device" => "DEVICE",
        "symlink" => "SYMLINK",
        _ => "PATH",
    }
}

fn fmt_owner(owner: &str, group: &str) -> String {
    match (owner, group) {
        ("", _) => String::new(),
        (owner, "") => owner.to_string(),
        (owner, group) => format!("{owner}:{group}"),
    }
}

fn fmt_modified(secs: Option<i64>) -> String {
    secs.and_then(libc::format_local_time).unwrap_or_default()
}

fn fmt_started(d: Duration) -> String {
    if d.is_zero() {
        return String::new();
    }
    format!("{} ago", format::duration(d))
}

fn fmt_memory(kb: i64) -> String {
    if kb <= 0 {
        return String::new();
    }
    format::memory(kb)
}

fn fmt_cpu(pct: f64) -> String {
    if pct <= 0.0 {
        return String::new();
    }
    format!("{pct:.1}%")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pid_output() {
        let r = pid::Info {
            pid: 42,
            process: "myproc".into(),
            user: "alice".into(),
            state: "sleeping".into(),
            command: "/usr/bin/myproc --flag".into(),
            exe: "/usr/bin/myproc".into(),
            cwd: "/home/alice".into(),
            memory_rss: 2048,
            fd_count: Some(10),
            started_ago: Duration::from_secs(90),
            ..Default::default()
        };
        let out = r.to_string();
        for s in [
            "PID 42",
            "myproc",
            "alice",
            "sleeping",
            "/usr/bin/myproc --flag",
            "2.0 MB",
            "10",
            "1m 30s ago",
        ] {
            assert!(out.contains(s), "missing {s:?} in:\n{out}");
        }
    }

    #[test]
    fn pid_skips_empty_fields() {
        let r = pid::Info {
            pid: 7,
            process: "tiny".into(),
            ..Default::default()
        };
        let out = r.to_string();
        assert_eq!(out, "PID 7\n  Process : tiny\n");
    }

    #[test]
    fn port_output() {
        let r = port::Info {
            summary: String::new(),
            port: 8080,
            protocol: "tcp",
            service_name: "http-alt",
            pid: 99,
            process: "server".into(),
            user: "bob".into(),
            command: "/usr/bin/server".into(),
            cwd: "/srv".into(),
            started_ago: Duration::from_secs(2 * 3600 + 5 * 60),
        };
        let out = r.to_string();
        for s in [
            "PORT 8080/tcp",
            "http-alt",
            "server (pid 99)",
            "bob",
            "/usr/bin/server",
            "/srv",
            "2h 5m ago",
        ] {
            assert!(out.contains(s), "missing {s:?} in:\n{out}");
        }
    }

    #[test]
    fn fmt_helpers() {
        assert_eq!(fmt_memory(0), "");
        assert_eq!(fmt_memory(-1), "");
        assert_eq!(fmt_memory(512), "512 KB");
        assert_eq!(fmt_memory(1024 * 1024), "1.0 GB");

        assert_eq!(fmt_started(Duration::ZERO), "");
        assert_eq!(fmt_started(Duration::from_secs(30)), "30s ago");

        assert_eq!(fmt_cpu(0.0), "");
        assert_eq!(fmt_cpu(12.345), "12.3%");

        assert_eq!(fmt_owner("", "root"), "");
        assert_eq!(fmt_owner("root", ""), "root");
        assert_eq!(fmt_owner("root", "wheel"), "root:wheel");

        assert_eq!(fmt_libs(None), "");
        assert_eq!(fmt_libs(Some(&[])), "static");
        assert_eq!(fmt_libs(Some(&["libc.so.6".to_string()])), "libc.so.6");

        assert_eq!(fmt_modified(None), "");
    }

    #[test]
    fn routes_and_listeners() {
        let routes = [
            ip::Route {
                interface: "eno1".into(),
                network: "0.0.0.0/0".into(),
                gateway: "192.168.1.1".into(),
                metric: 100,
            },
            ip::Route {
                interface: "eno1".into(),
                network: "192.168.1.0/24".into(),
                gateway: String::new(),
                metric: 100,
            },
        ];
        assert_eq!(
            fmt_routes(&routes),
            "0.0.0.0/0 via 192.168.1.1 (eno1), 192.168.1.0/24 direct (eno1)"
        );
        let listeners = [ip::Listener {
            port: 80,
            pid: 1,
            process: "nginx".into(),
        }];
        assert_eq!(fmt_listeners(&listeners), ":80 nginx (pid 1)");
    }
}
