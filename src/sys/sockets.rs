//! Parsing of the kernel socket tables in /proc/net/{tcp,udp}[6].

/// One row of a socket table. Addresses and ports are the kernel's raw hex.
pub struct SocketRow<'a> {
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

/// Iterates over the data rows of a socket table, skipping the header and
/// malformed rows.
pub fn socket_rows(data: &str) -> impl Iterator<Item = SocketRow<'_>> {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_rows_and_skips_header() {
        let data = "  sl  local_address rem_address   st tx_queue rx_queue tr tm->when retrnsmt   uid  timeout inode
   0: 0100007F:1F90 00000000:0000 0A 00000000:00000000 00:00000000 00000000  1000        0 99999 1 0000000000000000 100 0 0 10 0
   1: garbage
   2: 0100007F:1F91 0100007F:C350 01 00000000:00000000 00:00000000 00000000  1000        0 88888 1 0000000000000000 20 4 24 10 -1
";
        let rows: Vec<_> = socket_rows(data).collect();
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].addr, "0100007F");
        assert_eq!(rows[0].port, "1F90");
        assert_eq!(rows[0].inode, "99999");
        assert!(rows[0].is_listening());
        assert!(!rows[1].is_listening());
    }
}
