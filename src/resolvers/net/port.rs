//! Resolves a port number (1–65535) to the process that owns it. Reads
//! /proc/net/{tcp,udp}[6] to locate the socket inode, then walks /proc/*/fd
//! to find the owning PID.

use std::fs;
use std::time::Duration;

use crate::resolvers::{Error, Report, Resolver};
use crate::sys::procfs::{self, StatTimes, Status};
use crate::sys::sockets::socket_rows;

/// Information about the process bound to a TCP or UDP port.
#[allow(dead_code, reason = "resolver API; not every field is printed")]
#[derive(Debug)]
pub struct Info {
    pub summary: String,
    pub port: u16,
    /// "tcp" or "udp".
    pub protocol: &'static str,
    /// Well-known name, e.g. "http", "ssh".
    pub service_name: &'static str,
    pub pid: u32,
    pub process: String,
    pub user: String,
    pub command: String,
    pub cwd: String,
    pub started_ago: Duration,
}

/// The [`Resolver`] strategy for this module.
pub struct PortResolver;

impl Resolver for PortResolver {
    fn name(&self) -> &'static str {
        "port"
    }

    fn resolve(&self, input: &str) -> Result<Report, Error> {
        Ok(Box::new(resolve(input)?))
    }
}

/// Looks up the process owning the given TCP or UDP port.
pub fn resolve(input: &str) -> Result<Info, Error> {
    let port = input
        .parse::<u16>()
        .ok()
        .filter(|&p| p >= 1)
        .ok_or_else(|| format!("port: invalid input {input:?}"))?;

    let (inode, protocol) =
        find_socket_inode(port).ok_or_else(|| format!("port {port}: not listening"))?;
    let pid = procfs::inode_to_pid(inode)
        .ok_or_else(|| format!("port {port}: no process owns inode {inode}"))?;

    let process = procfs::read_comm(pid);
    Ok(Info {
        summary: format!("port {port}/{protocol} — {process} (pid {pid})"),
        port,
        protocol,
        service_name: well_known_service(port),
        pid,
        process,
        user: Status::read(pid).user(),
        command: procfs::read_cmdline(pid),
        cwd: procfs::read_cwd(pid),
        started_ago: StatTimes::read(pid).started_ago(),
    })
}

fn well_known_service(port: u16) -> &'static str {
    match port {
        20 => "ftp-data",
        21 => "ftp",
        22 => "ssh",
        23 => "telnet",
        25 => "smtp",
        53 => "dns",
        80 => "http",
        110 => "pop3",
        143 => "imap",
        443 => "https",
        465 => "smtps",
        587 => "smtp-submission",
        993 => "imaps",
        995 => "pop3s",
        3306 => "mysql",
        5432 => "postgresql",
        6379 => "redis",
        8080 => "http-alt",
        8443 => "https-alt",
        27017 => "mongodb",
        _ => "",
    }
}

/// Searches /proc/net/tcp[6], then /proc/net/udp[6], for a socket bound to
/// `port` and returns its inode and protocol.
fn find_socket_inode(port: u16) -> Option<(u64, &'static str)> {
    let hex_port = format!("{port:04X}");
    let tables = [
        ("/proc/net/tcp", "tcp"),
        ("/proc/net/tcp6", "tcp"),
        ("/proc/net/udp", "udp"),
        ("/proc/net/udp6", "udp"),
    ];
    tables.iter().find_map(|&(path, proto)| {
        let data = fs::read_to_string(path).ok()?;
        Some((parse_net_table(&data, &hex_port)?, proto))
    })
}

/// Scans a /proc/net/{tcp,udp}[6] table for the first socket whose local
/// port matches `hex_port` (e.g. "1F90") and returns its inode.
fn parse_net_table(data: &str, hex_port: &str) -> Option<u64> {
    socket_rows(data)
        .find(|row| row.port.eq_ignore_ascii_case(hex_port))?
        .inode
        .parse()
        .ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE_TCP: &str = "  sl  local_address rem_address   st tx_queue rx_queue tr tm->when retrnsmt   uid  timeout inode
   0: 00000000:1F90 00000000:0000 0A 00000000:00000000 00:00000000 00000000     0        0 12345 1 0000000000000000 100 0 0 10 0
   1: 00000000:0016 00000000:0000 0A 00000000:00000000 00:00000000 00000000     0        0 67890 1 0000000000000000 100 0 0 10 0
   2: 0F02000A:C4B2 0202000A:0050 01 00000000:00000000 00:00000000 00000000  1000        0 99999 1 0000000000000000 20 4 24 10 -1";

    #[test]
    fn parse_tcp() {
        let cases = [
            ("1F90", Some(12345)), // port 8080
            ("0016", Some(67890)), // port 22
            ("1f90", Some(12345)), // lowercase hex
            ("0050", None),        // not present as a local port
        ];
        for (hex_port, want) in cases {
            assert_eq!(parse_net_table(SAMPLE_TCP, hex_port), want, "{hex_port}");
        }
    }

    #[test]
    fn parse_udp() {
        // /proc/net/udp uses the same column layout as /proc/net/tcp.
        let sample = "  sl  local_address rem_address   st tx_queue rx_queue tr tm->when retrnsmt   uid  timeout inode
   0: 00000000:0035 00000000:0000 07 00000000:00000000 00:00000000 00000000   101        0 55555 2 0000000000000000 0
   1: 0100007F:14E9 00000000:0000 07 00000000:00000000 00:00000000 00000000  1000        0 77777 2 0000000000000000 0";
        assert_eq!(parse_net_table(sample, "0035"), Some(55555));
        assert_eq!(parse_net_table(sample, "14E9"), Some(77777));
        assert_eq!(parse_net_table(sample, "0050"), None);
    }

    #[test]
    fn resolve_invalid_input() {
        for input in ["0", "65536", "-1", "abc", "", "80a"] {
            assert!(resolve(input).is_err(), "resolve({input:?}) should fail");
        }
    }

    #[test]
    fn well_known() {
        let cases = [
            (22, "ssh"),
            (80, "http"),
            (443, "https"),
            (53, "dns"),
            (21, "ftp"),
            (25, "smtp"),
            (3306, "mysql"),
            (5432, "postgresql"),
            (6379, "redis"),
            (9999, ""),
            (0, ""),
            (65535, ""),
        ];
        for (port, want) in cases {
            assert_eq!(well_known_service(port), want, "{port}");
        }
    }

    #[test]
    fn resolve_own_listener() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let info = resolve(&port.to_string()).expect("own listener should resolve");
        assert_eq!(info.pid, std::process::id());
        assert_eq!(info.protocol, "tcp");
    }
}
