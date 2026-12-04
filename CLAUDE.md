# CLAUDE.md

This file provides guidance to Claude Code (claude.ai/code) when working with code in this repository.

## Build & Test

```
make build   # cargo build --release, copied to ./bin/huh
make test    # cargo test
make lint    # cargo fmt --check + cargo clippy -D warnings (falls back to cargo check)
```

## Key Constraints

- **No third-party runtime dependencies** — `[dependencies]` in `Cargo.toml` stays empty. Use only the Rust standard library and system interfaces (`/proc`, `lsblk`, `ss`, `ldd`, etc.). Dev-only deps (`[dev-dependencies]`) are fine.
- The few libc calls `std` lacks (`getnameinfo`, `getifaddrs`, `localtime_r`) are declared by hand in `src/sys.rs`. Keep all `unsafe` code in that module, each block with a `// SAFETY:` comment.
- Results must appear in under 500ms on normal hardware.
- Zero flags — input type is auto-detected by the classifier; no subcommands.

## Architecture

Strategy pattern: input → classifier (`src/classify.rs`) picks `Resolver` strategies → each `resolve()`s to a `Report` (`Box<dyn Display>`) → `main` prints them.

- `src/resolvers/mod.rs` defines the `Resolver` trait (`name()`, `resolve(input) -> Result<Report, Error>`). `main` only knows `classify` and this trait — never a concrete resolver.
- Each resolver module has a typed `resolve(input) -> Result<Info, Error>` (used by tests) and a unit struct (e.g. `PortResolver`) implementing `Resolver`.
- `src/print.rs` holds `impl Display for <module>::Info`, rendering via `format::render`.

Resolver modules (`src/resolvers/`):
- **net::port** — numeric 1–65535, reads `/proc/net/{tcp,udp}[6]`, resolves owning process
- **pid** — numeric, matches `/proc/<n>`
- **processname** — walks `/proc/*/comm` (via `pgrep` when available), queries systemd
- **device** — file/device path (`lstat`, `lsblk`, `findmnt`, `smartctl`)
- **binary** — name found in `$PATH` (`ldd`, `whatis`)
- **net::ip** — IPv4/IPv6 (reverse DNS, interfaces, `/proc/net/tcp`, `/proc/net/route`)

Shared helpers: `src/procfs.rs` (/proc and /etc parsing), `src/exec.rs` (`$PATH` lookup, running external tools). Tests live in `#[cfg(test)] mod tests` inside each module.

## Commit Style

Conventional commits: `feat:`, `fix:`, `refactor:`, `test:`, `docs:`, `chore:`
