//! Resolves a filesystem path (file, directory, block device, symlink, …) to
//! metadata. Uses `lstat` for base info, `findmnt` for mount/filesystem
//! details, `lsblk` for block-device specifics and `smartctl` for SMART
//! health status.

use std::collections::HashMap;
use std::fs::{self, FileType};
use std::os::unix::fs::{FileTypeExt, MetadataExt};

use crate::exec;
use crate::procfs;
use crate::resolvers::{Error, Report, Resolver};

/// Information about a filesystem path.
#[derive(Debug, Default)]
pub struct Info {
    pub summary: String,
    pub path: String,
    /// "file", "directory", "block device", "char device", "symlink", …
    pub file_type: &'static str,
    /// Bytes; non-zero only for regular files.
    pub size: u64,
    /// Permission bits, e.g. "-rw-r--r--".
    pub mode: String,
    pub owner: String,
    pub group: String,
    /// Last modification, as Unix seconds.
    pub modified: Option<i64>,
    /// Link target when `file_type` is "symlink".
    pub symlink: String,
    // Regular file / directory fields (from findmnt).
    pub device: String,
    pub mount_point: String,
    pub filesystem: String,
    // Block device fields (from lsblk / smartctl).
    /// Human-readable size, e.g. "500G".
    pub block_size: String,
    pub model: String,
    /// "sda1 → /boot, sda2 → /".
    pub mounts: String,
    pub smart: String,
}

/// The [`Resolver`] strategy for this module.
pub struct DeviceResolver;

impl Resolver for DeviceResolver {
    fn name(&self) -> &'static str {
        "path"
    }

    fn resolve(&self, input: &str) -> Result<Report, Error> {
        Ok(Box::new(resolve(input)?))
    }
}

/// Inspects `input` (an absolute or relative path) and returns filesystem
/// metadata along with information from external tools.
pub fn resolve(input: &str) -> Result<Info, Error> {
    let meta = fs::symlink_metadata(input).map_err(|e| format!("device: {e}"))?;
    let ft = meta.file_type();

    let mut r = Info {
        path: input.to_string(),
        file_type: file_type_name(ft),
        mode: perm_string(meta.mode()),
        modified: Some(meta.mtime()),
        size: if ft.is_file() { meta.len() } else { 0 },
        owner: procfs::lookup_id_file("/etc/passwd", &meta.uid().to_string()),
        group: procfs::lookup_id_file("/etc/group", &meta.gid().to_string()),
        ..Default::default()
    };

    if ft.is_symlink() {
        r.symlink = fs::read_link(input)
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_default();
    }

    if ft.is_block_device() {
        (r.block_size, r.model, r.mounts) = run_lsblk(input);
        r.smart = run_smartctl(input);
    } else {
        (r.mount_point, r.filesystem, r.device) = run_findmnt(input);
    }

    r.summary = format!("{input} — {}", r.file_type);
    Ok(r)
}

fn file_type_name(ft: FileType) -> &'static str {
    if ft.is_dir() {
        "directory"
    } else if ft.is_file() {
        "file"
    } else if ft.is_symlink() {
        "symlink"
    } else if ft.is_block_device() {
        "block device"
    } else if ft.is_char_device() {
        "char device"
    } else if ft.is_fifo() {
        "named pipe"
    } else if ft.is_socket() {
        "socket"
    } else {
        "unknown"
    }
}

/// Renders the permission bits of `mode` like `ls -l` without the file type,
/// e.g. "-rwxr-xr-x".
pub fn perm_string(mode: u32) -> String {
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

/// Returns the human-readable size, model name and a mount summary
/// ("part → mnt, …") for a block device.
fn run_lsblk(path: &str) -> (String, String, String) {
    let Some(out) = exec::run_ok(
        "lsblk",
        &[
            "--pairs",
            "--noheadings",
            "--output",
            "NAME,SIZE,FSTYPE,MOUNTPOINT,MODEL",
            "--",
            path,
        ],
    ) else {
        return Default::default();
    };

    let mut lines = out.trim().lines();
    let Some(first) = lines.next() else {
        return Default::default();
    };
    let first = parse_lsblk_line(first);
    let size = first.get("SIZE").cloned().unwrap_or_default();
    let model = first
        .get("MODEL")
        .map(|m| m.trim().to_string())
        .unwrap_or_default();

    let mounts: Vec<String> = lines
        .map(parse_lsblk_line)
        .filter_map(|row| {
            let mnt = row.get("MOUNTPOINT").filter(|m| !m.is_empty())?;
            Some(format!(
                "{} → {mnt}",
                row.get("NAME").map_or("", String::as_str)
            ))
        })
        .collect();
    (size, model, mounts.join(", "))
}

/// Parses one line of `lsblk --pairs` output, e.g.
/// `NAME="sda" SIZE="500G" FSTYPE="" MOUNTPOINT="" MODEL="Samsung SSD 870"`.
fn parse_lsblk_line(line: &str) -> HashMap<String, String> {
    let mut m = HashMap::new();
    let mut s = line;
    while let Some(eq) = s.find("=\"") {
        let key_start = s[..eq].rfind(' ').map_or(0, |i| i + 1);
        let key = &s[key_start..eq];
        s = &s[eq + 2..];
        let Some(end) = s.find('"') else { break };
        m.insert(key.to_string(), s[..end].to_string());
        s = &s[end + 1..];
    }
    m
}

/// Returns the mount target, filesystem type and source device for the
/// filesystem containing `path`.
fn run_findmnt(path: &str) -> (String, String, String) {
    let Some(out) = exec::run_ok(
        "findmnt",
        &[
            "--noheadings",
            "--raw",
            "--output",
            "TARGET,SOURCE,FSTYPE",
            "--target",
            path,
        ],
    ) else {
        return Default::default();
    };
    let mut fields = out.split_whitespace().map(str::to_string);
    let mount_point = fields.next().unwrap_or_default();
    let device = fields.next().unwrap_or_default();
    let fstype = fields.next().unwrap_or_default();
    (mount_point, fstype, device)
}

/// Returns the SMART overall-health status for a block device, or "" when
/// smartctl is unavailable or does not report health.
fn run_smartctl(path: &str) -> String {
    exec::run_any("smartctl", &["-H", "--", path])
        .and_then(|out| {
            out.lines()
                .filter(|l| l.contains("SMART overall-health"))
                .find_map(|l| Some(l.split_once(':')?.1.trim().to_string()))
        })
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    /// A fresh, empty temp directory removed on drop.
    struct TempDir(PathBuf);

    impl TempDir {
        fn new(tag: &str) -> Self {
            let dir = std::env::temp_dir().join(format!(
                "huh-test-{tag}-{}-{:?}",
                std::process::id(),
                std::thread::current().id()
            ));
            let _ = fs::remove_dir_all(&dir);
            fs::create_dir_all(&dir).unwrap();
            TempDir(dir)
        }

        fn path(&self, name: &str) -> String {
            self.0.join(name).to_string_lossy().into_owned()
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn nonexistent() {
        assert!(resolve("/nonexistent/path/xyz/abc").is_err());
    }

    #[test]
    fn directory() {
        let dir = TempDir::new("dir");
        let path = dir.path("");
        let r = resolve(&path).unwrap();
        assert_eq!(r.file_type, "directory");
        assert_eq!(r.path, path);
        assert_eq!(r.size, 0);
        assert!(!r.summary.is_empty());
        assert_eq!(r.mode.len(), 10);
    }

    #[test]
    fn regular_file() {
        let dir = TempDir::new("file");
        let path = dir.path("f");
        fs::write(&path, "hello").unwrap();
        let r = resolve(&path).unwrap();
        assert_eq!(r.file_type, "file");
        assert_eq!(r.size, 5);
        assert!(r.modified.is_some());
    }

    #[test]
    fn symlink() {
        let dir = TempDir::new("link");
        let target = dir.path("target");
        let link = dir.path("link");
        fs::write(&target, "x").unwrap();
        std::os::unix::fs::symlink(&target, &link).unwrap();
        let r = resolve(&link).unwrap();
        assert_eq!(r.file_type, "symlink");
        assert_eq!(r.symlink, target);
    }

    #[test]
    fn char_device() {
        let r = resolve("/dev/null").unwrap();
        assert_eq!(r.file_type, "char device");
        assert_eq!(r.mode, "-rw-rw-rw-");
    }

    #[test]
    fn perm_strings() {
        assert_eq!(perm_string(0o100755), "-rwxr-xr-x");
        assert_eq!(perm_string(0o644), "-rw-r--r--");
        assert_eq!(perm_string(0o4750), "-rwxr-x---");
        assert_eq!(perm_string(0), "----------");
    }

    #[test]
    fn lsblk_line() {
        let cases = [
            (
                r#"NAME="sda" SIZE="500G" FSTYPE="" MOUNTPOINT="" MODEL="Samsung SSD 870""#,
                [
                    ("NAME", "sda"),
                    ("SIZE", "500G"),
                    ("FSTYPE", ""),
                    ("MOUNTPOINT", ""),
                    ("MODEL", "Samsung SSD 870"),
                ],
            ),
            (
                r#"NAME="sda1" SIZE="512M" FSTYPE="vfat" MOUNTPOINT="/boot/efi" MODEL="""#,
                [
                    ("NAME", "sda1"),
                    ("SIZE", "512M"),
                    ("FSTYPE", "vfat"),
                    ("MOUNTPOINT", "/boot/efi"),
                    ("MODEL", ""),
                ],
            ),
        ];
        for (line, want) in cases {
            let got = parse_lsblk_line(line);
            for (k, v) in want {
                assert_eq!(got.get(k).map(String::as_str), Some(v), "{k} in {line}");
            }
        }
    }
}
