.PHONY: lint build

lint:
	cargo clippy --all-targets -- -D warnings

build:
	cargo build --release
