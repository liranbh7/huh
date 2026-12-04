.PHONY: all build test lint clean rebuild

all:
	$(MAKE) build
	$(MAKE) test
	$(MAKE) lint

build:
	cargo build --release
	mkdir -p bin
	cp target/release/huh bin/huh

rebuild:
	$(MAKE) clean
	$(MAKE) build

test:
	cargo test

# clippy and rustfmt are optional components; fall back to plain checks when
# they are not installed.
lint:
	@if cargo fmt --version >/dev/null 2>&1; then cargo fmt --check; else echo "rustfmt not installed, skipping format check"; fi
	@if cargo clippy --version >/dev/null 2>&1; then cargo clippy --all-targets -- -D warnings; else RUSTFLAGS="-D warnings" cargo check --all-targets; fi

clean:
	cargo clean
	rm -rf bin
