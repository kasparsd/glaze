.PHONY: help mac-build mac-build-test mac-identities mac-run mac-test mac-snapshots mac-dev rust-test win-ip win-ssh win-sync win-provision win-app license-test license-dev

MAC := apps/glaze-macos
APP := $(MAC)/build/Glaze.app

# Per-machine settings that aren't committed, e.g. the code-signing identity:
#   export GLAZE_SIGN_IDENTITY := Apple Development: Your Name (XXXXXXXXXX)
# Without it, mac-build signs ad hoc. `make mac-identities` lists what this Mac can sign with.
-include local.mk

help: ## List targets
	@grep -E '^[a-z-]+:.*##' $(MAKEFILE_LIST) | awk -F':.*## ' '{printf "  %-15s %s\n", $$1, $$2}'

mac-build: ## Build Glaze.app (universal, macOS 13+, bundles bzclient)
	$(MAC)/scripts/build-app.sh

mac-build-test: ## Like mac-build, but trusts local and staging license servers (test builds only)
	GLAZE_TEST_LICENSES=1 $(MAC)/scripts/build-app.sh

mac-identities: ## List this Mac's code-signing identities (for GLAZE_SIGN_IDENTITY in local.mk)
	security find-identity -v -p codesigning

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

license-test: ## License server (Cloudflare Worker) tests and typecheck
	cd apps/license-server && npm test && npm run typecheck

license-dev: ## License server at my.psss.localhost:8787 (local D1, simulated email)
	cd apps/license-server && npm run -s local:setup && npm run migrate:local && npm run dev

WINVM := tools/windows-vm/win.sh

win-ip: ## Address of the Windows dev VM (tools/windows-vm)
	@$(WINVM) ip

win-ssh: ## PowerShell in the Windows dev VM
	$(WINVM) ssh

win-sync: ## Copy this checkout to C:\glaze in the Windows dev VM
	$(WINVM) sync

win-provision: ## Install Git, Rust, MSVC build tools and .NET 10 in the Windows dev VM
	$(WINVM) provision

win-app: ## Build the Windows app (Glaze.App, Debug, ARM64) in the Windows dev VM
	$(WINVM) run 'cmd /c "cd apps\glaze-windows\src\Glaze.App && dotnet build -p:Platform=ARM64 2>&1"'
