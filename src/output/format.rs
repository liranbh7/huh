//! Consistent terminal output rendering for huh resolvers.

use std::fmt::{self, Write};
use std::time::Duration;

/// A single label/value pair in the output table.
pub struct Row<'a> {
    pub label: &'a str,
    pub value: String,
}

impl<'a> Row<'a> {
    pub fn new(label: &'a str, value: impl Into<String>) -> Self {
        Row {
            label,
            value: value.into(),
        }
    }
}

/// Writes a title line followed by aligned `label : value` rows to `w`.
/// Rows with an empty value are skipped.
pub fn render(w: &mut impl Write, title: &str, rows: &[Row]) -> fmt::Result {
    let width = rows
        .iter()
        .filter(|r| !r.value.is_empty())
        .map(|r| r.label.len())
        .max()
        .unwrap_or(0);

    writeln!(w, "{title}")?;
    for r in rows.iter().filter(|r| !r.value.is_empty()) {
        writeln!(w, "  {:<width$} : {}", r.label, r.value)?;
    }
    Ok(())
}

/// Formats `d` as "Xd Xh", "Xh Xm", "Xm Xs" or "Xs", omitting leading zero
/// units. Rounds to the nearest second.
pub fn duration(d: Duration) -> String {
    let total = (d + Duration::from_millis(500)).as_secs();
    let days = total / 86_400;
    let hours = total / 3_600 % 24;
    let mins = total / 60 % 60;
    let secs = total % 60;

    if days > 0 {
        format!("{days}d {hours}h")
    } else if hours > 0 {
        format!("{hours}h {mins}m")
    } else if mins > 0 {
        format!("{mins}m {secs}s")
    } else {
        format!("{secs}s")
    }
}

/// Returns a human-readable string for a byte count.
pub fn bytes(n: u64) -> String {
    const KB: u64 = 1 << 10;
    const MB: u64 = 1 << 20;
    const GB: u64 = 1 << 30;
    match n {
        GB.. => format!("{:.1} GB", n as f64 / GB as f64),
        MB.. => format!("{:.1} MB", n as f64 / MB as f64),
        KB.. => format!("{:.1} KB", n as f64 / KB as f64),
        _ => format!("{n} B"),
    }
}

/// Returns a human-readable string for a kilobyte value.
pub fn memory(kb: i64) -> String {
    if kb >= 1024 * 1024 {
        format!("{:.1} GB", kb as f64 / 1024.0 / 1024.0)
    } else if kb >= 1024 {
        format!("{:.1} MB", kb as f64 / 1024.0)
    } else {
        format!("{kb} KB")
    }
}

/// Renders the permission bits of `mode` like `ls -l` without the file type,
/// e.g. "-rwxr-xr-x".
pub fn permissions(mode: u32) -> String {
    let mut s = String::with_capacity(10);
    s.push('-');
    for shift in [6, 3, 0] {
        let bits = mode >> shift;
        s.push(if bits & 0o4 != 0 { 'r' } else { '-' });
        s.push(if bits & 0o2 != 0 { 'w' } else { '-' });
        s.push(if bits & 0o1 != 0 { 'x' } else { '-' });
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn permissions_cases() {
        assert_eq!(permissions(0o100755), "-rwxr-xr-x");
        assert_eq!(permissions(0o644), "-rw-r--r--");
        assert_eq!(permissions(0o4750), "-rwxr-x---");
        assert_eq!(permissions(0), "----------");
    }

    #[test]
    fn render_aligns_and_skips_empty() {
        let rows = [
            Row::new("A", "1"),
            Row::new("Longer", "2"),
            Row::new("VeryLongButEmpty", ""),
        ];
        let mut out = String::new();
        render(&mut out, "TITLE", &rows).unwrap();
        assert_eq!(out, "TITLE\n  A      : 1\n  Longer : 2\n");
    }

    #[test]
    fn memory_cases() {
        let cases = [
            (512, "512 KB"),
            (1024, "1.0 MB"),
            (2048, "2.0 MB"),
            (1536, "1.5 MB"),
            (1024 * 1024, "1.0 GB"),
            (1024 * 1024 * 2, "2.0 GB"),
        ];
        for (kb, want) in cases {
            assert_eq!(memory(kb), want, "memory({kb})");
        }
    }

    #[test]
    fn bytes_cases() {
        let cases = [
            (0, "0 B"),
            (1023, "1023 B"),
            (1024, "1.0 KB"),
            (1536, "1.5 KB"),
            (1 << 20, "1.0 MB"),
            (3 << 30, "3.0 GB"),
        ];
        for (n, want) in cases {
            assert_eq!(bytes(n), want, "bytes({n})");
        }
    }

    #[test]
    fn duration_cases() {
        let cases = [
            (Duration::from_secs(30), "30s"),
            (Duration::from_secs(90), "1m 30s"),
            (Duration::from_secs(90 * 60), "1h 30m"),
            (Duration::from_secs(50 * 3600), "2d 2h"),
            (Duration::from_millis(1500), "2s"),
            (Duration::from_millis(1499), "1s"),
        ];
        for (d, want) in cases {
            assert_eq!(duration(d), want, "duration({d:?})");
        }
    }
}
