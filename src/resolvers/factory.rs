//! The resolver factory: inspects the input and returns the [`Resolver`]
//! strategies to try, in order.
//!
//! Resolvers are stateless unit structs, so the factory hands out `'static`
//! references instead of constructing new objects. If a resolver ever needs
//! configuration, this is the one place that would start building them.

use std::net::IpAddr;

use super::Resolver;
use super::binary::BinaryResolver;
use super::device::DeviceResolver;
use super::net::ip::IpResolver;
use super::net::port::PortResolver;
use super::pid::PidResolver;
use super::processname::ProcessNameResolver;
use crate::sys::{exec, procfs};

/// A resolver strategy handed out by the factory.
pub type Strategy = &'static dyn Resolver;

pub const MIN_PORT: i64 = 1;
pub const MAX_PORT: i64 = 65535;
pub const MIN_PID: i64 = 1;
/// PIDs can go up to 2^22 on 64-bit Linux.
pub const MAX_PID: i64 = 1 << 22;

/// Returns the resolvers that could match `input`, in the order to try them.
/// Numeric inputs may match both port and PID. An empty result means the
/// input is not recognised.
pub fn for_input(input: &str) -> Vec<Strategy> {
    if let Ok(n) = input.parse::<i64>() {
        let mut found: Vec<Strategy> = Vec::new();
        if (MIN_PORT..=MAX_PORT).contains(&n) {
            found.push(&PortResolver);
        }
        if (MIN_PID..=MAX_PID).contains(&n) {
            found.push(&PidResolver);
        }
        if !found.is_empty() {
            return found;
        }
    }

    if input.starts_with('/') || input.starts_with("./") || input.starts_with("../") {
        return vec![&DeviceResolver];
    }

    if input.parse::<IpAddr>().is_ok() {
        return vec![&IpResolver];
    }

    if exec::look_path(input).is_some() {
        let mut found: Vec<Strategy> = vec![&BinaryResolver];
        if is_running_process(input) {
            found.push(&ProcessNameResolver);
        }
        return found;
    }

    if is_running_process(input) {
        return vec![&ProcessNameResolver];
    }

    Vec::new()
}

/// Reports whether any /proc/*/comm matches `name` exactly.
fn is_running_process(name: &str) -> bool {
    procfs::pids().any(|pid| {
        std::fs::read_to_string(format!("/proc/{pid}/comm")).is_ok_and(|c| c.trim() == name)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The names of the strategies chosen for `input`.
    fn names(input: &str) -> Vec<&'static str> {
        for_input(input).iter().map(|r| r.name()).collect()
    }

    #[test]
    fn for_input_path() {
        for input in ["/etc/hosts", "./foo", "../bar"] {
            assert_eq!(names(input), ["path"], "input {input:?}");
        }
    }

    #[test]
    fn for_input_ip() {
        for input in ["127.0.0.1", "::1", "fe80::1", "8.8.8.8"] {
            assert_eq!(names(input), ["ip"], "input {input:?}");
        }
    }

    #[test]
    fn for_input_binary() {
        // "sh" exists on any POSIX system.
        assert!(names("sh").contains(&"binary"));
    }

    #[test]
    fn for_input_unknown() {
        assert!(for_input("thisprobablydoesnotexist_xyzzy").is_empty());
    }

    #[test]
    fn for_input_numeric_pid() {
        assert!(names("1").contains(&"pid"));
    }

    #[test]
    fn for_input_numeric_port_and_pid() {
        // 65000 is in both the port range and the PID range.
        assert_eq!(names("65000"), ["port", "pid"]);
    }

    #[test]
    fn for_input_numeric_out_of_port_range() {
        // 99999 exceeds MAX_PORT but is within MAX_PID.
        assert_eq!(names("99999"), ["pid"]);
    }

    #[test]
    fn for_input_zero() {
        assert!(for_input("0").is_empty());
    }

    #[test]
    fn running_process() {
        let Ok(comm) = std::fs::read_to_string("/proc/1/comm") else {
            return; // cannot read /proc/1/comm
        };
        assert!(is_running_process(comm.trim()));
        assert!(!is_running_process("thisprocnamedoesnotexist_xyzzy"));
    }
}
