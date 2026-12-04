//! Thin, safe wrappers over the few libc functions the standard library does
//! not expose: reverse DNS (`getnameinfo`), interface addresses
//! (`getifaddrs`) and local time (`localtime_r`).
//!
//! libc is already linked by `std` on Linux, so declaring these by hand adds
//! no dependency. All `unsafe` code in the crate lives in this module.

use std::ffi::{CStr, c_char, c_int, c_long, c_uint, c_void};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

const AF_INET: u16 = 2;
const AF_INET6: u16 = 10;
const NI_NAMEREQD: c_int = 8;
const NI_MAXHOST: usize = 1025;

#[repr(C)]
struct SockaddrIn {
    sin_family: u16,
    sin_port: u16,
    sin_addr: [u8; 4],
    sin_zero: [u8; 8],
}

#[repr(C)]
struct SockaddrIn6 {
    sin6_family: u16,
    sin6_port: u16,
    sin6_flowinfo: u32,
    sin6_addr: [u8; 16],
    sin6_scope_id: u32,
}

/// Generic `struct sockaddr` header: only the family is read through it.
#[repr(C)]
struct Sockaddr {
    sa_family: u16,
}

#[repr(C)]
struct Ifaddrs {
    ifa_next: *mut Ifaddrs,
    ifa_name: *mut c_char,
    ifa_flags: c_uint,
    ifa_addr: *mut Sockaddr,
    ifa_netmask: *mut Sockaddr,
    ifa_ifu: *mut Sockaddr,
    ifa_data: *mut c_void,
}

#[repr(C)]
struct Tm {
    tm_sec: c_int,
    tm_min: c_int,
    tm_hour: c_int,
    tm_mday: c_int,
    tm_mon: c_int,
    tm_year: c_int,
    tm_wday: c_int,
    tm_yday: c_int,
    tm_isdst: c_int,
    tm_gmtoff: c_long,
    tm_zone: *const c_char,
}

unsafe extern "C" {
    fn getnameinfo(
        sa: *const Sockaddr,
        salen: u32,
        host: *mut c_char,
        hostlen: u32,
        serv: *mut c_char,
        servlen: u32,
        flags: c_int,
    ) -> c_int;
    fn getifaddrs(ifap: *mut *mut Ifaddrs) -> c_int;
    fn freeifaddrs(ifa: *mut Ifaddrs);
    fn localtime_r(timep: *const i64, result: *mut Tm) -> *mut Tm;
}

/// Returns the hostname for `ip` via the system resolver (/etc/hosts, DNS,
/// …), or `None` when no name is registered.
pub fn reverse_lookup(ip: IpAddr) -> Option<String> {
    let mut host = [0 as c_char; NI_MAXHOST];
    let rc = match ip {
        IpAddr::V4(v4) => {
            let sa = SockaddrIn {
                sin_family: AF_INET,
                sin_port: 0,
                sin_addr: v4.octets(),
                sin_zero: [0; 8],
            };
            // SAFETY: `sa` is a valid sockaddr_in of the stated length and
            // `host` is a writable buffer of the stated length.
            unsafe {
                getnameinfo(
                    (&raw const sa).cast(),
                    size_of::<SockaddrIn>() as u32,
                    host.as_mut_ptr(),
                    host.len() as u32,
                    std::ptr::null_mut(),
                    0,
                    NI_NAMEREQD,
                )
            }
        }
        IpAddr::V6(v6) => {
            let sa = SockaddrIn6 {
                sin6_family: AF_INET6,
                sin6_port: 0,
                sin6_flowinfo: 0,
                sin6_addr: v6.octets(),
                sin6_scope_id: 0,
            };
            // SAFETY: as above, for sockaddr_in6.
            unsafe {
                getnameinfo(
                    (&raw const sa).cast(),
                    size_of::<SockaddrIn6>() as u32,
                    host.as_mut_ptr(),
                    host.len() as u32,
                    std::ptr::null_mut(),
                    0,
                    NI_NAMEREQD,
                )
            }
        }
    };
    if rc != 0 {
        return None;
    }
    // SAFETY: on success getnameinfo writes a NUL-terminated string to `host`.
    let name = unsafe { CStr::from_ptr(host.as_ptr()) }.to_string_lossy();
    let name = name.strip_suffix('.').unwrap_or(&name);
    (!name.is_empty()).then(|| name.to_string())
}

/// Returns (interface name, address) for every IPv4/IPv6 address assigned
/// to a local network interface.
pub fn interface_addrs() -> Vec<(String, IpAddr)> {
    let mut head: *mut Ifaddrs = std::ptr::null_mut();
    // SAFETY: getifaddrs writes a list head to `head` on success.
    if unsafe { getifaddrs(&mut head) } != 0 {
        return Vec::new();
    }

    let mut result = Vec::new();
    let mut cur = head;
    while !cur.is_null() {
        // SAFETY: `cur` is a node of the list returned by getifaddrs, which
        // stays valid until freeifaddrs below. `ifa_addr` may be null; when
        // not, its family tells which concrete sockaddr type it points to.
        unsafe {
            let ifa = &*cur;
            if !ifa.ifa_addr.is_null() && !ifa.ifa_name.is_null() {
                let addr = match (*ifa.ifa_addr).sa_family {
                    AF_INET => {
                        let sa = &*ifa.ifa_addr.cast::<SockaddrIn>();
                        Some(IpAddr::V4(Ipv4Addr::from(sa.sin_addr)))
                    }
                    AF_INET6 => {
                        let sa = &*ifa.ifa_addr.cast::<SockaddrIn6>();
                        Some(IpAddr::V6(Ipv6Addr::from(sa.sin6_addr)))
                    }
                    _ => None,
                };
                if let Some(addr) = addr {
                    let name = CStr::from_ptr(ifa.ifa_name).to_string_lossy().into_owned();
                    result.push((name, addr));
                }
            }
            cur = ifa.ifa_next;
        }
    }
    // SAFETY: `head` came from a successful getifaddrs and is freed once.
    unsafe { freeifaddrs(head) };
    result
}

/// Formats a Unix timestamp in the local time zone as "YYYY-MM-DD HH:MM".
pub fn format_local_time(secs: i64) -> Option<String> {
    // SAFETY: all-zero is a valid `Tm` (integers and a null pointer).
    let mut tm: Tm = unsafe { std::mem::zeroed() };
    // SAFETY: both pointers are valid for the duration of the call.
    if unsafe { localtime_r(&secs, &mut tm) }.is_null() {
        return None;
    }
    Some(format!(
        "{:04}-{:02}-{:02} {:02}:{:02}",
        tm.tm_year + 1900,
        tm.tm_mon + 1,
        tm.tm_mday,
        tm.tm_hour,
        tm.tm_min
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loopback_is_on_an_interface() {
        let addrs = interface_addrs();
        assert!(
            addrs
                .iter()
                .any(|(_, a)| *a == IpAddr::V4(Ipv4Addr::LOCALHOST)),
            "127.0.0.1 not found in {addrs:?}"
        );
    }

    #[test]
    fn reverse_lookup_localhost() {
        // 127.0.0.1 is in /etc/hosts on virtually every system.
        if let Some(name) = reverse_lookup(IpAddr::V4(Ipv4Addr::LOCALHOST)) {
            assert!(!name.ends_with('.'));
        }
    }

    #[test]
    fn local_time_shape() {
        let s = format_local_time(1_700_000_000).unwrap();
        assert_eq!(s.len(), "2023-11-14 22:13".len());
        assert!(s.starts_with("2023-11-1"));
    }
}
