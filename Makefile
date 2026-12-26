# Model checks, generated code and native application tests. BUTTERMILK is a buttermilk-lang checkout,
# with its binaries built (`cd lean && lake build buttermilk buttermilk-model buttermilk-reference`).
BUTTERMILK ?= ../buttermilk-lang
BIN := $(BUTTERMILK)/lean/.lake/build/bin

.PHONY: check notices
check: notices
	$(BIN)/buttermilk check dispatch.bm
	$(BIN)/buttermilk test dispatch.bm
	$(BIN)/buttermilk-model --equations dispatch.bm identity.equations.json
	$(BIN)/buttermilk-model --equations dispatch.bm authentication.equations.json
	$(BIN)/buttermilk-model --equations dispatch.bm updates.equations.json
	$(BIN)/buttermilk-model --equations dispatch.bm onboarding.equations.json
	$(BIN)/buttermilk-model --equations dispatch.bm add-repository.equations.json
	$(BIN)/buttermilk-model --equations dispatch.bm management.equations.json
	$(BIN)/buttermilk-model --equations dispatch.bm branches.equations.json
	$(BIN)/buttermilk-model --equations dispatch.bm scheduling.equations.json
	$(BIN)/buttermilk-model --equations dispatch.bm offline.equations.json
	$(BIN)/buttermilk-model --equations dispatch.bm push.equations.json
	$(BIN)/buttermilk-model --equations dispatch.bm pull.equations.json
	$(BIN)/buttermilk-model --equations dispatch.bm logic.equations.json
	$(BIN)/buttermilk-model --equations dispatch.bm summary.equations.json
	$(BIN)/buttermilk-model --equations dispatch.bm divergence.equations.json
	node compare/tick.mjs $(BUTTERMILK)
	$(BIN)/buttermilk-model --config onboarding.model
	node compare/compare.mjs $(BUTTERMILK)
	rust/check.sh $(BUTTERMILK)
	$(MAKE) app

# The Rune app: build it, run its tests, and check every component and screen against the
# design's reference images (rust/app/README.md). About 15 s once built.
.PHONY: app
app:
	cd rust && RUSTFLAGS=-Dwarnings cargo build -p dispatch
	cd rust && RUSTFLAGS=-Dwarnings cargo test -q -p dispatch
	cd rust && ./target/debug/snapcheck
	python3 design/check-hover.py rust/target/debug/dispatch rust/target/hover

notices:
	python3 rust/notices.py

# Only release compiles the production identity. Package the very binary
# that supplied the metadata and artwork, without a second Cargo invocation.
RUNE_REV := 21f209d022f5ed65bfaf819e14a51bd9e2671925
RUNE_CLI := rust/target/tools/bin/rune

$(RUNE_CLI):
	cd rust && cargo install --quiet --git https://github.com/anomalyco/rune --rev $(RUNE_REV) rune-cli --root target/tools

.PHONY: bundle run release
BUNDLE_OUT ?= target/bundle
bundle release: notices $(RUNE_CLI)
	cd rust && cargo build --locked -p dispatch --bin dispatch $(if $(filter release,$@),--release --features production)
	cd rust && set -eu; \
	bin=target/$(if $(filter release,$@),release,debug)/dispatch; \
	name=$$("$$bin" --bundle-name); id=$$("$$bin" --bundle-id); \
	version=$$("$$bin" --version); build=$$("$$bin" --build-number); \
	icon=$$("$$bin" --bundle-icon); \
	./target/tools/bin/rune bundle -p dispatch --bin dispatch --bin-path "$$bin" --name "$$name" --id "$$id" \
		--version "$$version" --build-version "$$build" \
		--resource ../LICENSE:Licenses/LICENSE --resource ../NOTICE:Licenses/NOTICE \
		--resource ../BRANDING.md:Licenses/BRANDING.md \
		--resource ../THIRD_PARTY_LICENSES.md:Licenses/THIRD_PARTY_LICENSES.md \
		--icon "$$icon" --usage LSUIElement=1 --format app --out-dir "$(BUNDLE_OUT)"; \
	plist="$(BUNDLE_OUT)/$$name.app/Contents/Info.plist"; \
	test "$$(plutil -extract CFBundleShortVersionString raw "$$plist")" = "$$version"; \
	test "$$(plutil -extract CFBundleVersion raw "$$plist")" = "$$build"

run: bundle
	cd rust && open "$(BUNDLE_OUT)/$$(target/debug/dispatch --bundle-name).app"

.PHONY: sparkle-sdk dmg distribution
sparkle-sdk:
	bash packaging/sdk.sh

dmg distribution: release sparkle-sdk
	bash packaging/link.sh "$(CURDIR)/rust/target/sparkle-$$(cat packaging/sparkle-version)"
	bash packaging/package.sh $(if $(filter distribution,$@),distribution,preview)
