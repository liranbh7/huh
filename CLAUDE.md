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
- The few libc calls `std` lacks (`getnameinfo`, `getifaddrs`, `localtime_r`) are declared by hand in `src/sys/libc.rs`. Keep all `unsafe` code in that module, each block with a `// SAFETY:` comment.
- Results must appear in under 500ms on normal hardware.
- Zero flags — input type is auto-detected by the resolver factory; no subcommands.

## Architecture

Strategy + factory: input → factory (`resolvers::for_input`, in `src/resolvers/factory.rs`) picks `Resolver` strategies → each `resolve()`s to a `Report` (`Box<dyn Display>`) → `main` prints them.

- `src/resolvers/mod.rs` defines the `Resolver` trait (`name()`, `resolve(input) -> Result<Report, Error>`). `main` only knows `for_input` and this trait — never a concrete resolver.
- Each resolver module has a typed `resolve(input) -> Result<Info, Error>` (used by tests) and a unit struct (e.g. `PortResolver`) implementing `Resolver`.
- `src/output/print.rs` holds `impl Display for <module>::Info`, rendering via `output::format::render`.

Resolver modules (`src/resolvers/`):
- **net::port** — numeric 1–65535, reads `/proc/net/{tcp,udp}[6]`, resolves owning process
- **pid** — numeric, matches `/proc/<n>`
- **processname** — walks `/proc/*/comm` (via `pgrep` when available), queries systemd
- **device** — file/device path (`lstat`, `lsblk`, `findmnt`, `smartctl`)
- **binary** — name found in `$PATH` (`ldd`, `whatis`)
- **net::ip** — IPv4/IPv6 (reverse DNS, interfaces, `/proc/net/tcp`, `/proc/net/route`)

Source layout:

```
src/
  main.rs          entry point: args, dispatch through the Resolver trait
  resolvers/       Resolver trait (mod.rs), factory.rs (input → strategies to try),
                   one module per input type (net/ groups port and ip)
  output/          format.rs (table renderer, units, permissions), print.rs (Display impls)
  sys/             OS helpers shared by resolvers:
                   procfs.rs (/proc/<pid>), sockets.rs (/proc/net tables),
                   users.rs (/etc/passwd, /etc/group), exec.rs ($PATH, external tools),
                   libc.rs (FFI; the only unsafe code)
```

Resolvers hold raw data (e.g. `mode: u32`); turning it into display text belongs in `output/`. Helpers used by more than one resolver go in `sys/`, not inside a resolver. Tests live in `#[cfg(test)] mod tests` inside each module.

## Commit Style

Conventional commits: `feat:`, `fix:`, `refactor:`, `test:`, `docs:`, `chore:`
