//! Helpers for locating executables in $PATH and running external tools.

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;

/// Searches $PATH for an executable named `name`, like `which`. A name that
/// contains a slash is checked directly instead of being searched for.
/// Relative $PATH entries (including empty ones) are skipped.
pub fn look_path(name: &str) -> Option<PathBuf> {
    if name.is_empty() {
        return None;
    }
    if name.contains('/') {
        let p = PathBuf::from(name);
        return is_executable(&p).then_some(p);
    }
    let path_var = std::env::var_os("PATH")?;
    std::env::split_paths(&path_var)
        .filter(|dir| dir.is_absolute())
        .map(|dir| dir.join(name))
        .find(|p| is_executable(p))
}

fn is_executable(p: &Path) -> bool {
    fs::metadata(p).is_ok_and(|m| !m.is_dir() && m.permissions().mode() & 0o111 != 0)
}

/// The captured result of running an external command.
pub struct Output {
    pub stdout: String,
    pub success: bool,
}

/// Runs `cmd` with `args`, capturing stdout and discarding stderr. Stdin is
/// closed. Returns `None` when the command cannot be started (e.g. it is not
/// installed).
pub fn run(cmd: &str, args: &[&str]) -> Option<Output> {
    let out = Command::new(cmd).args(args).output().ok()?;
    Some(Output {
        stdout: String::from_utf8_lossy(&out.stdout).into_owned(),
        success: out.status.success(),
    })
}

/// Runs a command and returns its stdout only if it exited successfully.
pub fn run_ok(cmd: &str, args: &[&str]) -> Option<String> {
    run(cmd, args).filter(|o| o.success).map(|o| o.stdout)
}

/// Runs a command and returns its stdout if it exited successfully or, on
/// failure, still produced output (tools like `ldd` and `smartctl` use
/// non-zero exit codes to report status, not just errors).
pub fn run_any(cmd: &str, args: &[&str]) -> Option<String> {
    run(cmd, args)
        .filter(|o| o.success || !o.stdout.is_empty())
        .map(|o| o.stdout)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn look_path_finds_sh() {
        let p = look_path("sh").expect("sh should be in $PATH");
        assert!(p.is_absolute());
        assert!(p.ends_with("sh"));
    }

    #[test]
    fn look_path_missing() {
        assert!(look_path("__no_such_binary__").is_none());
        assert!(look_path("").is_none());
    }

    #[test]
    fn look_path_rejects_non_executable() {
        assert!(look_path("/etc/hosts").is_none());
        assert!(look_path("/etc").is_none());
    }

    #[test]
    fn run_reports_status() {
        assert!(run("__no_such_binary__", &[]).is_none());
        assert_eq!(run_ok("echo", &["hi"]).as_deref(), Some("hi\n"));
        assert!(run_ok("false", &[]).is_none());
    }
}
