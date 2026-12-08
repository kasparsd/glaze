.PHONY: help mac-build mac-run mac-test mac-snapshots mac-dev rust-test

MAC := apps/glaze-macos
APP := $(MAC)/build/Glaze.app

help: ## List targets
	@grep -E '^[a-z-]+:.*##' $(MAKEFILE_LIST) | awk -F':.*## ' '{printf "  %-15s %s\n", $$1, $$2}'

mac-build: ## Build Glaze.app (universal, macOS 13+, bundles bzclient)
	$(MAC)/scripts/build-app.sh

mac-run: mac-build ## Build, then (re)launch Glaze.app
	-pkill -x Glaze
	open $(APP)

mac-dev: ## Run from source (swift run), no bundle
	cd $(MAC) && swift run Glaze

mac-test: ## Swift tests for the macOS app
	cd $(MAC) && swift test

mac-snapshots: ## Refresh apps/glaze-macos/snapshots
	cd $(MAC) && swift run GlazeSnapshot

rust-test: ## Rust workspace tests
	cargo test --workspace
