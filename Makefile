.PHONY: lint build plugin install

lint:
	cargo clippy --all-targets -- -D warnings

build:
	cargo build --release

plugin: build
	mkdir -p plugin/bin
	cp target/release/squire plugin/bin/squire.new
	mv plugin/bin/squire.new plugin/bin/squire

install:
	@command -v cargo >/dev/null || { echo "squire needs Rust. Install it from https://rustup.rs, open a new terminal, then run make install again."; exit 1; }
	@command -v claude >/dev/null || { echo "squire needs Claude Code. Install it from https://claude.com/claude-code, then run make install again."; exit 1; }
	@echo "Building squire..."
	@$(MAKE) --no-print-directory plugin >/dev/null || { echo "squire did not build. The error is above; run make plugin to see it in full."; exit 1; }
	@echo "Adding squire to Claude Code..."
	@claude plugin install squire --marketplace "$(CURDIR)" >/dev/null 2>&1 \
		|| claude plugin update squire@squire >/dev/null 2>&1 \
		|| { echo "Claude Code did not take the plugin. Run: claude plugin install squire --marketplace \"$(CURDIR)\" to see why."; exit 1; }
	@echo "Done. Start a new Claude Code session and squire launches its agents."
