.PHONY: lint build plugin install release

lint:
	cargo clippy --all-targets -- -D warnings

ifeq ($(OS),Windows_NT)
ENDING := .exe
endif

build:
	cargo build --release

plugin: build
	mkdir -p plugin/bin
	cp target/release/squire$(ENDING) plugin/bin/squire-local.new
	mv plugin/bin/squire-local.new plugin/bin/squire-local$(ENDING)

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

release:
	@test -n "$(VERSION)" || { echo "Name the version: make release VERSION=0.2.0"; exit 1; }
	@test "$$(git branch --show-current)" = master || { echo "Release from master."; exit 1; }
	@test -z "$$(git status --porcelain)" || { echo "Commit your changes first, then run make release again."; exit 1; }
	sed -i '' 's/"version": "[^"]*"/"version": "$(VERSION)"/' plugin/.claude-plugin/plugin.json
	sed -i '' 's/^version = "[^"]*"/version = "$(VERSION)"/' cli/Cargo.toml
	$(MAKE) --no-print-directory plugin
	git diff --quiet || git commit -m "release: squire $(VERSION)" -- plugin/.claude-plugin/plugin.json cli/Cargo.toml Cargo.lock
	git tag v$(VERSION)
	git push origin v$(VERSION)
	@commit=$$(git rev-parse HEAD); attempt=0; run=; \
	while [ -z "$$run" ] && [ $$attempt -lt 30 ]; do \
		sleep 2; attempt=$$((attempt + 1)); \
		run=$$(gh run list --workflow release.yml --commit $$commit --json databaseId --jq '.[0].databaseId'); \
	done; \
	test -n "$$run" || { echo "GitHub never started the release build for v$(VERSION). Master was not pushed."; exit 1; }; \
	gh run watch $$run --exit-status || { echo "The release build for v$(VERSION) failed. Master was not pushed."; exit 1; }
	git push origin master
