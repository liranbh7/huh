//! Resolves a name found in $PATH to metadata: file info from `stat`, shared
//! library dependencies from `ldd` and a one-line description from `whatis`.

use std::fs;
use std::os::unix::fs::MetadataExt;

use crate::exec;
use crate::procfs;
use crate::resolvers::{Error, Report, Resolver};

use super::device::perm_string;

/// Information about an executable found in $PATH.
#[allow(dead_code, reason = "resolver API; not every field is printed")]
#[derive(Debug)]
pub struct Info {
    pub summary: String,
    pub name: String,
    pub path: String,
    pub size: u64,
    pub mode: String,
    pub owner: String,
    pub group: String,
    /// One-line summary from whatis.
    pub description: String,
    /// Shared library names from ldd; `None` when ldd reports none.
    pub linked_libs: Option<Vec<String>>,
}

/// The [`Resolver`] strategy for this module.
pub struct BinaryResolver;

impl Resolver for BinaryResolver {
    fn name(&self) -> &'static str {
        "binary"
    }

    fn resolve(&self, input: &str) -> Result<Report, Error> {
        Ok(Box::new(resolve(input)?))
    }
}

/// Looks up `input` in $PATH and returns executable metadata.
pub fn resolve(input: &str) -> Result<Info, Error> {
    let path =
        exec::look_path(input).ok_or_else(|| format!("binary: {input:?} not found in $PATH"))?;
    let meta = fs::metadata(&path).map_err(|e| format!("binary: {e}"))?;
    let path = path.to_string_lossy().into_owned();

    let description = run_whatis(input);
    let summary = if description.is_empty() {
        path.clone()
    } else {
        format!("{path} — {description}")
    };

    Ok(Info {
        summary,
        name: input.to_string(),
        size: meta.len(),
        mode: perm_string(meta.mode()),
        owner: procfs::lookup_id_file("/etc/passwd", &meta.uid().to_string()),
        group: procfs::lookup_id_file("/etc/group", &meta.gid().to_string()),
        description,
        linked_libs: run_ldd(&path),
        path,
    })
}

/// Returns the one-line description for `name` from the whatis database, or
/// "" when whatis is unavailable or has no entry.
fn run_whatis(name: &str) -> String {
    exec::run_ok("whatis", &["--", name])
        .and_then(|out| parse_whatis(&out))
        .unwrap_or_default()
}

/// Extracts the description from the first line of whatis output, e.g.
/// "ls (1) - list directory contents".
fn parse_whatis(out: &str) -> Option<String> {
    let line = out.lines().next()?.trim();
    let (_, desc) = line.split_once(" - ")?;
    Some(desc.trim().to_string())
}

/// Returns the shared library names for `path`, or `None` for static
/// binaries or when ldd is unavailable.
fn run_ldd(path: &str) -> Option<Vec<String>> {
    parse_ldd(&exec::run_any("ldd", &["--", path])?)
}

fn parse_ldd(out: &str) -> Option<Vec<String>> {
    let mut libs = Vec::new();
    for line in out.lines().map(str::trim).filter(|l| !l.is_empty()) {
        if line.contains("not a dynamic executable") {
            return None;
        }
        // "libname.so.X => /path/to/lib (0xaddr)": keep only the left side.
        if let Some((name, _)) = line.split_once("=>") {
            let name = name.trim();
            if !name.is_empty() {
                libs.push(name.to_string());
            }
        }
    }
    (!libs.is_empty()).then_some(libs)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolve_ls() {
        if exec::look_path("ls").is_none() {
            return;
        }
        let r = resolve("ls").unwrap();
        assert_eq!(r.name, "ls");
        assert!(!r.path.is_empty());
        assert!(r.size > 0);
        assert_eq!(r.mode.len(), 10);
        assert!(!r.summary.is_empty());
    }

    #[test]
    fn resolve_missing() {
        assert!(resolve("__no_such_binary__").is_err());
    }

    #[test]
    fn whatis_parsing() {
        assert_eq!(
            parse_whatis("ls (1)               - list directory contents\nls (1p) - list\n")
                .as_deref(),
            Some("list directory contents")
        );
        assert_eq!(parse_whatis("ls: nothing appropriate.\n"), None);
        assert_eq!(parse_whatis(""), None);
    }

    #[test]
    fn ldd_parsing() {
        let out = "\tlinux-vdso.so.1 (0x00007ffd)\n\
                   \tlibtinfo.so.6 => /lib64/libtinfo.so.6 (0x00007f1)\n\
                   \tlibc.so.6 => /lib64/libc.so.6 (0x00007f2)\n\
                   \t/lib64/ld-linux-x86-64.so.2 (0x00007f3)\n";
        assert_eq!(
            parse_ldd(out),
            Some(vec!["libtinfo.so.6".to_string(), "libc.so.6".to_string()])
        );
        assert_eq!(parse_ldd("\tnot a dynamic executable\n"), None);
        assert_eq!(parse_ldd("\tstatically linked\n"), None);
    }
}
