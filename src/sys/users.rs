//! User and group name lookup from /etc/passwd and /etc/group.

use std::fs;

/// Returns the user name for `uid`, or the number itself if unknown.
pub fn user_name(uid: u32) -> String {
    lookup_id_file("/etc/passwd", uid)
}

/// Returns the group name for `gid`, or the number itself if unknown.
pub fn group_name(gid: u32) -> String {
    lookup_id_file("/etc/group", gid)
}

/// Finds a numeric ID in field 2 of a colon-separated file and returns the
/// name in field 0. Falls back to the ID itself when the file cannot be read
/// or the ID is absent.
fn lookup_id_file(path: &str, id: u32) -> String {
    let id = id.to_string();
    let Ok(data) = fs::read_to_string(path) else {
        return id;
    };
    data.lines()
        .map(|line| line.splitn(4, ':').collect::<Vec<_>>())
        .find(|parts| parts.len() >= 3 && parts[2] == id)
        .map_or(id, |parts| parts[0].to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn root_is_known() {
        assert_eq!(user_name(0), "root");
        assert_eq!(group_name(0), "root");
    }

    #[test]
    fn unknown_falls_back_to_number() {
        assert_eq!(user_name(4_000_000_123), "4000000123");
        assert_eq!(lookup_id_file("/nonexistent", 42), "42");
    }
}
