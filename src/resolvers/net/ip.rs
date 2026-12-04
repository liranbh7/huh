//! Resolves an IP address (IPv4 or IPv6) to its kind, hostname, local
//! interface, listening sockets and matching kernel routes.

use std::fmt::Write;
use std::fs;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

use crate::resolvers::{Error, Report, Resolver};
use crate::sys::libc;
use crate::sys::procfs;
use crate::sys::sockets::socket_rows;

/// Information about an IP address.
#[allow(dead_code, reason = "resolver API; not every field is printed")]
#[derive(Debug)]
pub struct Info {
    pub summary: String,
    pub ip: String,
    /// 4 or 6.
    pub version: u8,
    /// "loopback", "private", "link-local", "multicast", "public" or "unspecified".
    pub kind: &'static str,
    /// First reverse-DNS result, empty if none.
    pub hostname: String,
    /// Local interface name if this IP is assigned to one.
    pub interface: String,
    /// TCP sockets in LISTEN state bound to this IP (local IPs only).
    pub listeners: Vec<Listener>,
    /// Kernel routes that cover this IP (non-local IPv4 only).
    pub routes: Vec<Route>,
}

/// A TCP port in LISTEN state bound to the IP.
#[allow(dead_code, reason = "resolver API; not every field is printed")]
#[derive(Debug)]
pub struct Listener {
    pub port: u16,
    pub pid: u32,
    pub process: String,
}

/// A kernel routing table entry that covers the IP.
#[allow(dead_code, reason = "resolver API; not every field is printed")]
#[derive(Debug)]
pub struct Route {
    pub interface: String,
    /// CIDR notation, e.g. "192.168.1.0/24".
    pub network: String,
    /// Empty if directly connected.
    pub gateway: String,
    pub metric: i64,
}

/// The [`Resolver`] strategy for this module.
pub struct IpResolver;

impl Resolver for IpResolver {
    fn name(&self) -> &'static str {
        "ip"
    }

    fn resolve(&self, input: &str) -> Result<Report, Error> {
        Ok(Box::new(resolve(input)?))
    }
}

/// Inspects the given IP address and returns metadata about it.
pub fn resolve(input: &str) -> Result<Info, Error> {
    let ip = parse_ip(input).ok_or_else(|| format!("ip: invalid address {input:?}"))?;

    let kind = classify(ip);
    let hostname = libc::reverse_lookup(ip).unwrap_or_default();
    let interface = local_interface(ip);
    let (listeners, routes) = if interface.is_empty() {
        // Routes are only meaningful for addresses not assigned locally.
        (Vec::new(), find_routes(ip))
    } else {
        (find_listeners(ip), Vec::new())
    };

    let summary = if hostname.is_empty() {
        format!("{input} — {kind}")
    } else {
        format!("{input} — {hostname} ({kind})")
    };

    Ok(Info {
        summary,
        ip: input.to_string(),
        version: if ip.is_ipv4() { 4 } else { 6 },
        kind,
        hostname,
        interface,
        listeners,
        routes,
    })
}

/// Parses an IP address, treating IPv4-mapped IPv6 (::ffff:a.b.c.d) as IPv4.
fn parse_ip(input: &str) -> Option<IpAddr> {
    Some(input.parse::<IpAddr>().ok()?.to_canonical())
}

/// Returns the address category for human display.
fn classify(ip: IpAddr) -> &'static str {
    if ip.is_unspecified() {
        "unspecified"
    } else if ip.is_loopback() {
        "loopback"
    } else if ip.is_multicast() {
        "multicast"
    } else if is_link_local(ip) {
        "link-local"
    } else if is_private(ip) {
        "private"
    } else {
        "public"
    }
}

fn is_link_local(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => v4.is_link_local(), // 169.254.0.0/16
        IpAddr::V6(v6) => v6.segments()[0] & 0xffc0 == 0xfe80, // fe80::/10
    }
}

fn is_private(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => v4.is_private(), // 10/8, 172.16/12, 192.168/16
        IpAddr::V6(v6) => v6.segments()[0] & 0xfe00 == 0xfc00, // fc00::/7
    }
}

/// Returns the name of the local interface that has `ip` assigned, or "".
fn local_interface(ip: IpAddr) -> String {
    libc::interface_addrs()
        .into_iter()
        .find(|(_, addr)| addr.to_canonical() == ip)
        .map(|(name, _)| name)
        .unwrap_or_default()
}

/// Returns TCP listeners bound to `ip` or the wildcard address.
fn find_listeners(ip: IpAddr) -> Vec<Listener> {
    match ip {
        IpAddr::V4(v4) => scan_listeners("/proc/net/tcp", &ipv4_hex(v4), "00000000"),
        IpAddr::V6(v6) => scan_listeners("/proc/net/tcp6", &ipv6_hex(v6), &"0".repeat(32)),
    }
}

/// Encodes an IPv4 address in the little-endian hex format of /proc/net/tcp.
fn ipv4_hex(ip: Ipv4Addr) -> String {
    let [a, b, c, d] = ip.octets();
    format!("{d:02X}{c:02X}{b:02X}{a:02X}")
}

/// Encodes an IPv6 address in the little-endian-per-u32 hex format of
/// /proc/net/tcp6.
fn ipv6_hex(ip: Ipv6Addr) -> String {
    let mut s = String::with_capacity(32);
    for g in ip.octets().chunks_exact(4) {
        let _ = write!(s, "{:02X}{:02X}{:02X}{:02X}", g[3], g[2], g[1], g[0]);
    }
    s
}

/// Reads a /proc/net/tcp[6] table and returns all LISTEN sockets whose local
/// address matches `hex_ip` or `wildcard`.
fn scan_listeners(path: &str, hex_ip: &str, wildcard: &str) -> Vec<Listener> {
    let Ok(data) = fs::read_to_string(path) else {
        return Vec::new();
    };
    socket_rows(&data)
        .filter(|row| row.is_listening())
        .filter(|row| {
            row.addr.eq_ignore_ascii_case(hex_ip) || row.addr.eq_ignore_ascii_case(wildcard)
        })
        .filter_map(|row| {
            let port = u16::from_str_radix(row.port, 16).ok()?;
            let pid = procfs::inode_to_pid(row.inode.parse().ok()?)?;
            Some(Listener {
                port,
                pid,
                process: procfs::read_comm(pid),
            })
        })
        .collect()
}

/// Returns entries from /proc/net/route that cover `ip`. IPv4 only: the IPv6
/// routing table has a different format.
fn find_routes(ip: IpAddr) -> Vec<Route> {
    let IpAddr::V4(v4) = ip else {
        return Vec::new();
    };
    match fs::read_to_string("/proc/net/route") {
        Ok(data) => parse_routes(&data, v4),
        Err(_) => Vec::new(),
    }
}

fn parse_routes(data: &str, ip: Ipv4Addr) -> Vec<Route> {
    let ip = u32::from(ip);
    data.lines()
        .skip(1)
        .filter_map(|line| {
            let fields: Vec<&str> = line.split_whitespace().collect();
            if fields.len() < 8 {
                return None;
            }
            let dest = hex_to_ip(fields[1])?;
            let gateway = hex_to_ip(fields[2])?;
            let mask = hex_to_ip(fields[7])?;
            if ip & u32::from(mask) != u32::from(dest) {
                return None;
            }
            Some(Route {
                interface: fields[0].to_string(),
                network: cidr(dest, mask),
                gateway: if gateway.is_unspecified() {
                    String::new()
                } else {
                    gateway.to_string()
                },
                metric: fields[6].parse().unwrap_or(0),
            })
        })
        .collect()
}

/// Formats a network as "addr/prefix", or "addr/hexmask" when the mask is not
/// a contiguous prefix.
fn cidr(addr: Ipv4Addr, mask: Ipv4Addr) -> String {
    let m = u32::from(mask);
    if m.leading_ones() + m.trailing_zeros() == 32 {
        format!("{addr}/{}", m.leading_ones())
    } else {
        format!("{addr}/{m:08x}")
    }
}

/// Parses a little-endian 32-bit hex string (as used in /proc/net/route).
fn hex_to_ip(s: &str) -> Option<Ipv4Addr> {
    let n = u32::from_str_radix(s, 16).ok()?;
    Some(Ipv4Addr::from(n.to_le_bytes()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolve_invalid() {
        assert!(resolve("not-an-ip").is_err());
    }

    #[test]
    fn resolve_loopback_v4() {
        let r = resolve("127.0.0.1").unwrap();
        assert_eq!(r.version, 4);
        assert_eq!(r.kind, "loopback");
        assert!(!r.summary.is_empty());
        // Local IPs report Interface + Listeners, never Routes.
        assert_eq!(r.interface, "lo");
        assert!(r.routes.is_empty());
    }

    #[test]
    fn resolve_loopback_v6() {
        let r = resolve("::1").unwrap();
        assert_eq!(r.version, 6);
        assert_eq!(r.kind, "loopback");
    }

    #[test]
    fn resolve_v4_mapped() {
        let r = resolve("::ffff:10.0.0.1").unwrap();
        assert_eq!(r.version, 4);
        assert_eq!(r.kind, "private");
    }

    #[test]
    fn classify_cases() {
        let cases = [
            ("0.0.0.0", "unspecified"),
            ("::", "unspecified"),
            ("127.0.0.1", "loopback"),
            ("::1", "loopback"),
            ("169.254.1.1", "link-local"),
            ("fe80::1", "link-local"),
            ("febf::1", "link-local"),
            ("fec0::1", "public"),
            ("224.0.0.1", "multicast"),
            ("ff02::1", "multicast"),
            ("10.1.2.3", "private"),
            ("172.16.0.1", "private"),
            ("172.31.0.1", "private"),
            ("172.32.0.1", "public"),
            ("192.168.0.1", "private"),
            ("fc00::1", "private"),
            ("fdff::1", "private"),
            ("8.8.8.8", "public"),
            ("2001:4860:4860::8888", "public"),
        ];
        for (input, want) in cases {
            assert_eq!(classify(parse_ip(input).unwrap()), want, "{input}");
        }
    }

    #[test]
    fn hex_to_ip_cases() {
        let cases = [
            ("0101A8C0", "192.168.1.1"),
            ("0100007F", "127.0.0.1"),
            ("00000000", "0.0.0.0"),
        ];
        for (input, want) in cases {
            assert_eq!(hex_to_ip(input).unwrap().to_string(), want, "{input}");
        }
        assert!(hex_to_ip("not-hex").is_none());
    }

    #[test]
    fn hex_encodings() {
        assert_eq!(ipv4_hex(Ipv4Addr::LOCALHOST), "0100007F");
        assert_eq!(
            ipv6_hex(Ipv6Addr::LOCALHOST),
            "00000000000000000000000001000000"
        );
    }

    #[test]
    fn routes_parse() {
        let data =
            "Iface\tDestination\tGateway \tFlags\tRefCnt\tUse\tMetric\tMask\t\tMTU\tWindow\tIRTT
eno1\t00000000\t0144A8C0\t0003\t0\t0\t100\t00000000\t0\t0\t0
eno1\t0044A8C0\t00000000\t0001\t0\t0\t100\t00FCFFFF\t0\t0\t0
docker0\t000011AC\t00000000\t0001\t0\t0\t0\t0000FFFF\t0\t0\t0
";
        let routes = parse_routes(data, Ipv4Addr::new(192, 168, 68, 5));
        assert_eq!(routes.len(), 2);
        assert_eq!(routes[0].network, "0.0.0.0/0");
        assert_eq!(routes[0].gateway, "192.168.68.1");
        assert_eq!(routes[0].metric, 100);
        assert_eq!(routes[1].network, "192.168.68.0/22");
        assert_eq!(routes[1].gateway, "");
        assert_eq!(routes[1].interface, "eno1");

        let routes = parse_routes(data, Ipv4Addr::new(8, 8, 8, 8));
        assert_eq!(routes.len(), 1);
    }

    #[test]
    fn cidr_non_contiguous_mask() {
        assert_eq!(
            cidr(Ipv4Addr::new(10, 0, 0, 0), Ipv4Addr::new(255, 0, 255, 0)),
            "10.0.0.0/ff00ff00"
        );
    }

    #[test]
    fn routes_ipv6_empty() {
        assert!(find_routes(IpAddr::V6(Ipv6Addr::LOCALHOST)).is_empty());
    }

    #[test]
    fn listeners_find_own_socket() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let found = find_listeners(IpAddr::V4(Ipv4Addr::LOCALHOST));
        assert!(
            found
                .iter()
                .any(|l| l.port == port && l.pid == std::process::id()),
            "port {port} not in {found:?}"
        );
    }
}
