export PATH := $(HOME)/.cargo/bin:$(PATH)

.PHONY: build release test check fmt lint clean

build:
	cargo build

release:
	cargo build --release

test:
	cargo test

fmt:
	cargo fmt

lint:
	cargo fmt --check
	cargo clippy --all-targets -- -D warnings

check: lint test

clean:
	cargo clean
