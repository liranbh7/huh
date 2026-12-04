---
name: add-resolver
description: Scaffold a new resolver module for huh. Use when adding support for a new input type (port, process, device, binary, or a new one). Pass the resolver name as an argument.
disable-model-invocation: false
---

The user wants to add a new resolver named `$ARGUMENTS`.

huh uses the Strategy pattern: each resolver implements the `Resolver` trait in `src/resolvers/mod.rs`, the factory (`resolvers::for_input` in `src/resolvers/factory.rs`) picks which strategies to try, and `main` only talks to the trait. Adding a resolver never touches `main.rs`.

## 1. Create the resolver module

Create `src/resolvers/<resolver_name>.rs` with:
- A module doc comment (`//!`) explaining what input types this resolver handles
- A `pub struct Info` with at minimum a `pub summary: String` field
- A typed `pub fn resolve(input: &str) -> Result<Info, Error>` function
- The strategy: a unit struct implementing the trait

  ```rust
  use crate::resolvers::{Error, Report, Resolver};

  pub struct MyResolver;

  impl Resolver for MyResolver {
      fn name(&self) -> &'static str {
          "mytype"
      }

      fn resolve(&self, input: &str) -> Result<Report, Error> {
          Ok(Box::new(resolve(input)?))
      }
  }
  ```
- A `#[cfg(test)] mod tests` block with table-driven tests covering a happy path and an error case

Register it with `pub mod <resolver_name>;` in `src/resolvers/mod.rs`.

Note: nested namespaces are fine when the resolver belongs to a logical group (e.g. `src/resolvers/net/port.rs`, `src/resolvers/net/ip.rs`, registered in `src/resolvers/net/mod.rs`).

## 2. Add the report rendering

Edit `src/output/print.rs`: add `impl Display for myresolver::Info` that builds a `[Row; N]` with `Row::new(label, value)` and calls `format::render(f, &title, &rows)`.

## 3. Wire into the factory

Edit `src/resolvers/factory.rs`: import `MyResolver` and add detection logic in `for_input()` that returns (or pushes) `&MyResolver` for matching inputs, respecting the existing precedence. Add a test using the `names()` helper.

## 4. Nothing to do in main.rs

`main` dispatches through the `Resolver` trait, so it needs no changes.

## 5. Verify

Run `make build && make test && make lint` to confirm everything compiles and tests pass. Use the Rust standard library only — `[dependencies]` in `Cargo.toml` must stay empty. Shared OS helpers go in `src/sys/` (any libc call `std` lacks goes in `src/sys/libc.rs`); display formatting goes in `src/output/format.rs`. Use conventional commit style for any commit messages.
