//! Network resolvers: ports and IP addresses.

pub mod ip;
pub mod port;

/// Iterates over the data rows of a /proc/net/{tcp,udp}[6] table, skipping
/// the header and malformed rows.
pub(crate) fn socket_rows(data: &str) -> impl Iterator<Item = SocketRow<'_>> {
    data.lines().skip(1).filter_map(|line| {
        let fields: Vec<&str> = line.split_whitespace().collect();
        if fields.len() < 10 {
            return None;
        }
        let (addr, port) = fields[1].rsplit_once(':')?;
        Some(SocketRow {
            addr,
            port,
            state: fields[3],
            inode: fields[9],
        })
    })
}

pub(crate) struct SocketRow<'a> {
    pub addr: &'a str,
    pub port: &'a str,
    pub state: &'a str,
    pub inode: &'a str,
}

impl SocketRow<'_> {
    /// TCP_LISTEN is state 0x0A.
    pub fn is_listening(&self) -> bool {
        self.state.eq_ignore_ascii_case("0A")
    }
}
