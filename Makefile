.PHONY: lint build plugin

lint:
	cargo clippy --all-targets -- -D warnings

build:
	cargo build --release

plugin: build
	mkdir -p plugin/bin
	cp target/release/squire plugin/bin/squire.new
	mv plugin/bin/squire.new plugin/bin/squire
