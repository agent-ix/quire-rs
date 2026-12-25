# =============================================================================
# quire-rs Makefile
# =============================================================================

CARGO ?= cargo
QUOIN ?= quoin
EVIDENCE_TARGET ?= target/release-evidence
RELEASE_QUOIN ?= $(EVIDENCE_TARGET)/quoin/node_modules/.bin/quoin
ifndef MUTANTS_RUN_ID
MUTANTS_RUN_ID := $(shell date -u +%Y%m%dT%H%M%S%N)-$(shell od -An -N8 -tx1 /dev/urandom | tr -d ' \n')
endif
MUTANTS_OUTPUT_DIR ?= $(HOME)/.local/state/quire-rs/mutations/$(MUTANTS_RUN_ID)

# Limits of every fuzz run (NFR-011).
FUZZ_LIMITS := -timeout=5 -malloc_limit_mb=100

.PHONY: help
help:
	@echo "Available targets:"
	@echo "  make fmt              - Format with rustfmt"
	@echo "  make fmt-check        - Verify formatting (part of make ci)"
	@echo "  make evidence         - Run SUITE-001 at a release tag and package Quoin evidence"
	@echo "  make lint             - Clippy with -D warnings"
	@echo "  make test             - cargo test, then the binding suite (pytest)"
	@echo "  make evidence         - trace-emitting Rust suite plus a Quoin run record"
	@echo "  make test-fr051-e10   - Run pinned Rust/Python/TypeScript emitter E-10 fixtures"
	@echo "  make build            - Release build"
	@echo "  make clean            - cargo clean"
	@echo "  make deny             - cargo deny license and all-feature dependency bans"
	@echo "  make audit-property   - Enforce FR-052-CON-1: no GrammarFinding in the property classifier"
	@echo "  make validate         - Validate spec/ with the locked engine + schema stack (#212 gate)"
	@echo "  make ci               - Local pre-merge gates (fmt-check + lint + test + deny + audit-property + audit-static + validate)"
	@echo ""
	@echo "Hardening (on demand; no schedule runs them):"
	@echo "  make cargo-audit      - cargo audit (RUSTSEC advisories)"
	@echo "  make semver-check     - Compare the public API with the last release tag (NFR-010)"
	@echo "  make mutants          - Run behavioral mutants and retain results under MUTANTS_OUTPUT_DIR"
	@echo "  make real-tool-test   - Report whether this repository has applicable real-tool tests"
	@echo "  make fuzz             - 60s smoke run of each cargo-fuzz target"
	@echo "  make kani             - Bounded proofs of small position and decision logic"
	@echo "  make audit-static     - Run all scripts/audits/*.sh (globbed, #353)"
	@echo "  make hardening        - On demand: audit-static + cargo-audit + mutants + fuzz + loom + sanitize"

# =============================================================================
# Format / Lint / Test
# =============================================================================

.PHONY: fmt
fmt:
	$(CARGO) fmt --all

.PHONY: fmt-check
fmt-check:
	$(CARGO) fmt --all -- --check

.PHONY: lint
lint:
	$(CARGO) clippy --locked --all-targets -- -D warnings
	$(CARGO) clippy --locked --all-targets --features python -- -D warnings
	$(CARGO) clippy --locked -p quire-bench --all-targets -- -D warnings

# The `python` feature was not compiled by the original default lint and test
# targets. FR-056 added a field to `GrammarVocabularies`,
# two PyO3 struct literals were not updated, and quire-rs shipped two
# releases unable to build a wheel at all — discovered only when the wheel job
# was finally dispatched. CLAUDE.md already says a `src/grammar/` change must
# pass `make ci-python`; nothing enforced it.
#
# This is the cheap half: it type-checks the binding without needing a built
# wheel or an interpreter, so a missing field can no longer reach a tag. It
# does NOT replace `make test-python`, which runs the binding suite, the only
# verification of the PyO3-parity criteria.
#
# Its own CARGO_TARGET_DIR on purpose: `--features python` resolves a different
# feature set, and sharing the default target dir makes the next `cargo test`
# link against artifacts built for the other set — which surfaces as bogus
# "trait Serialize is not implemented" errors on types that plainly derive it.
.PHONY: check-python
check-python:
	CARGO_TARGET_DIR=target/python-check $(CARGO) check --locked --features python --quiet

# PLAT-868 (found during PLAT-851's review, deferred to the ticket that first
# makes the feature load-bearing): `python-symbols` is now `default`, so a
# plain `cargo check`/`make ci` does exercise it — but that alone would not
# have caught the gap PLAT-851 left, since a feature the whole default build
# quietly carries is never proven to compile *in isolation* from the other
# default features (`rust-symbols`, `resolve-file`). This leg is the minimal
# build: no default features, `python-symbols` alone, so a break in
# `src/symbols/python.rs` or its `quire-code-extraction`/`python` dependency
# edge fails here even if some other default feature happened to mask it.
# Own `CARGO_TARGET_DIR`, same reason `check-python` above has one: a
# `--no-default-features` resolve is a different feature set, and sharing the
# default target dir makes the next `cargo test` link against artifacts built
# for the other set.
.PHONY: check-python-symbols
check-python-symbols:
	CARGO_TARGET_DIR=target/python-symbols-check $(CARGO) check --locked --no-default-features --features python-symbols --quiet

# PLAT-882: `typescript.rs` now depends unconditionally on the
# `typescript-symbols` feature (default on; off under `wasm`, see that
# feature's own Cargo.toml comment). This checks the feature builds clean in
# isolation — `--no-default-features` so it can never pass merely because
# `default` happens to also carry the feature — the same minimal-build
# discipline `check-python`/`check-wasm` already enforce for their own
# features. Its own CARGO_TARGET_DIR for the same reason `check-python` has
# one: a different feature set must not link against artifacts built for
# another and surface as a bogus trait-not-implemented error.
# PLAT-874: the only configuration in which the "this build has no adapter"
# arm of symbol extraction executes is one with every adapter feature off (the
# `wasm` shape). Nothing else gates it, so run the `tc206` tests there. Scoped
# to those tests on purpose: the rest of the lib suite expects Rust symbols.
.PHONY: check-no-adapters
check-no-adapters:
	CARGO_TARGET_DIR=target/no-adapters-check $(CARGO) test --locked --lib --no-default-features --features resolve-file --quiet -- tc206

.PHONY: check-typescript-symbols
check-typescript-symbols:
	CARGO_TARGET_DIR=target/typescript-symbols-check $(CARGO) check --locked --no-default-features --features typescript-symbols --quiet

# PLAT-362: the shell adapter's `shell-symbols` feature builds in isolation, for
# the reason `check-typescript-symbols` does.
.PHONY: check-shell-symbols
check-shell-symbols:
	CARGO_TARGET_DIR=target/shell-symbols-check $(CARGO) check --locked --no-default-features --features shell-symbols --quiet

# Auxiliary Rust tooling tests. `check-python` is a cargo type-check of the
# PyO3 binding and collects no Python tests.
.PHONY: check-tools
check-tools:
	$(CARGO) test --locked -p quire-bench

.PHONY: release-evidence-preflight
release-evidence-preflight:
	python3 tests/python/release_evidence_checks.py

.PHONY: evidence
# FR-095: run SUITE-001 once at the exact tagged commit on Terra, then package
# its evidence for attachment to that tag's GitHub Release. The tag workflow
# validates and retains this bundle; it never runs the suite a second time.
evidence:
	@set -eu; \
	  python3 scripts/check_release_evidence_checkout.py --repo-root .; \
	  python3 tests/python/release_evidence_checks.py; \
	  tag=$${RELEASE_TAG:-$$(git describe --tags --exact-match HEAD)}; \
	  printf '%s\n' "$$tag" | grep -Eq '^v[0-9]+\.[0-9]+\.[0-9]+$$' || { echo "evidence: HEAD must be an exact vMAJOR.MINOR.PATCH tag" >&2; exit 1; }; \
	  commit=$$(git rev-parse HEAD); \
	  test "$$(git rev-parse "refs/tags/$$tag^{commit}")" = "$$commit" || { echo "evidence: tag does not resolve to HEAD" >&2; exit 1; }; \
	  tag_created_at=$$(git for-each-ref --format='%(taggerdate:unix)' "refs/tags/$$tag"); \
	  test -n "$$tag_created_at" || { echo "evidence: release tag must be annotated" >&2; exit 1; }; \
	  mkdir -p "$(EVIDENCE_TARGET)"; \
	  python3 -c 'import shutil, sys; from pathlib import Path; [shutil.rmtree(Path(p), ignore_errors=True) for p in sys.argv[1:]]' \
	    "$(EVIDENCE_TARGET)/bundle" "$(EVIDENCE_TARGET)/release-evidence-bundle" "$(EVIDENCE_TARGET)/verified" "$(EVIDENCE_TARGET)/process-provider"; \
	  python3 -c 'import sys; from pathlib import Path; Path(sys.argv[1]).unlink(missing_ok=True)' "$(EVIDENCE_TARGET)/release-evidence.tar.gz"; \
	  python3 -c 'import sys; from pathlib import Path; Path(sys.argv[1]).unlink(missing_ok=True)' "$(EVIDENCE_TARGET)/junit.xml"; \
	  backup="$(EVIDENCE_TARGET)/bindings.committed.json"; \
	  cp spec/evidence/bindings.json "$$backup"; \
	  restore_bindings() { cp "$$backup" spec/evidence/bindings.json; }; \
	  trap restore_bindings EXIT; \
	  npm install --prefix "$(EVIDENCE_TARGET)/quoin" --userconfig /dev/null \
	    --ignore-scripts --no-audit --no-fund --registry=https://registry.npmjs.org \
	    @agent-ix/quoin@0.30.1; \
	  git clone --quiet --depth 1 --branch v0.31.0 https://github.com/agent-ix/spec-artifacts-process "$(EVIDENCE_TARGET)/process-provider"; \
	  test "$$(git -C "$(EVIDENCE_TARGET)/process-provider" rev-parse HEAD)" = "28c8d2ccf03a477ac07c9955de59c7c2a873238a"; \
	  CARGO_TARGET_DIR="$(EVIDENCE_TARGET)/cargo" CARGO_BUILD_JOBS=4 cargo install --locked \
	    --git https://github.com/agent-ix/ix-trace-rs \
	    --rev 8a0ec153a097036e257cdc8e0ba391bf4dea93d1 \
	    --root "$(EVIDENCE_TARGET)/tools" ix-trace-run; \
	  status=0; \
	  CARGO_TARGET_DIR="$(EVIDENCE_TARGET)/cargo" CARGO_BUILD_JOBS=4 \
	    "$(EVIDENCE_TARGET)/tools/bin/ix-trace-run" --locked --workspace --jobs=4 \
	    --features ix-trace-rs/emit --output "$(EVIDENCE_TARGET)/junit.xml" \
	    -- --test-threads=4 || status=$$?; \
	  test -s "$(EVIDENCE_TARGET)/junit.xml" || { echo "evidence: ix-trace-run wrote no JUnit report" >&2; exit 1; }; \
	  "$(RELEASE_QUOIN)" evidence record --repo . --suite SUITE-001 --kind Unit \
	    --config-root "$(EVIDENCE_TARGET)/config" --no-project-config \
	    --module "$(EVIDENCE_TARGET)/process-provider/spec_artifacts_process" \
	    --adapter junit --tool 'ix-trace-run 0.1.0+8a0ec153' \
	    --results "$(EVIDENCE_TARGET)/junit.xml" --json > "$(EVIDENCE_TARGET)/record-result.json"; \
	  if [ "$$status" -ne 0 ]; then exit "$$status"; fi; \
	  run_path=$$(python3 -c 'import json,sys; print(json.load(open(sys.argv[1]))["run_path"])' "$(EVIDENCE_TARGET)/record-result.json"); \
	  python3 scripts/package_release_evidence.py \
	    --source-root . --committed-bindings "$$backup" \
	    --run-record "$$run_path" --junit-results "$(EVIDENCE_TARGET)/junit.xml" \
	    --expected-tag "$$tag" --expected-commit "$$commit" \
	    --tag-created-at "$$tag_created_at" \
	    --archive "$(EVIDENCE_TARGET)/release-evidence.tar.gz"; \
	  restore_bindings; \
	  trap - EXIT; \
	  python3 scripts/verify_release_evidence.py \
	    --archive "$(EVIDENCE_TARGET)/release-evidence.tar.gz" --source-root . \
	    --expected-tag "$$tag" --expected-commit "$$commit" \
	    --tag-created-at "$$tag_created_at" \
	    --output-dir "$(EVIDENCE_TARGET)/verified"

.PHONY: test-fr051-e10
test-fr051-e10:
	python3 -m pytest -q scripts/tests/test_fr051_e10_e2e.py

# The PyO3 binding suite (FR-023) imports a built extension, so it installs one
# into a private virtualenv. Its own CARGO_TARGET_DIR for the reason
# `check-python` has one, and a release build, as the wheel ships.
PYTHON ?= python3
BINDINGS_DIR ?= target/bindings
BINDINGS_VENV = $(BINDINGS_DIR)/venv
# These assert wall-clock timings and fail on a loaded host; `ci-python` runs them.
WALL_CLOCK_TESTS = \
	tests/python/test_bindings.py::test_new_module_functions_release_the_gil_under_concurrent_calls \
	tests/python/test_fr023_gil.py::test_concurrent_load_repo_calls_release_the_gil \
	tests/python/test_speedup.py::test_binding_load_beats_pure_python

.PHONY: test-python
test-python:
	$(PYTHON) -m venv $(BINDINGS_VENV)
	$(BINDINGS_VENV)/bin/python -m pip install --quiet maturin==1.13.3 pytest==9.0.2 PyYAML==6.0.3
	CARGO_TARGET_DIR=$(BINDINGS_DIR) VIRTUAL_ENV=$(abspath $(BINDINGS_VENV)) \
		$(BINDINGS_VENV)/bin/maturin develop --locked --release
	$(BINDINGS_VENV)/bin/python -m pytest tests/python -q $(WALL_CLOCK_TESTS:%=--deselect %)

.PHONY: test
# The binding suite runs second, so a failure there hides no Rust result.
test:
	$(CARGO) test --locked
	$(MAKE) test-python

# The C and C++ adapters are opt-in (FR-051-AC-63), so `make test` compiles
# neither them nor their tests.
.PHONY: test-c-family
test-c-family:
	$(CARGO) test --locked --features c-symbols,cpp-symbols

.PHONY: test-csharp
test-csharp:
	$(CARGO) test --locked --features csharp-symbols --test it -- csharp_symbols:: impact_languages::csharp::

.PHONY: test-java
test-java:
	$(CARGO) test --locked --features java-symbols --test it -- java_ impact_languages::java::

.PHONY: test-go
test-go:
	$(CARGO) test --locked --features go-symbols --test it -- go_ impact_languages::go::

.PHONY: test-ada
test-ada:
	$(CARGO) test --locked --features ada-symbols --test it -- ada_symbols::

.PHONY: build
build:
	$(CARGO) build --locked --release

.PHONY: clean
clean:
	$(CARGO) clean

# =============================================================================
# Supply chain & safety
# =============================================================================

.PHONY: deny
deny:
	$(CARGO) deny --locked --workspace check licenses
	$(CARGO) deny --locked --workspace --all-features check bans

# PLAT-868 (found during PLAT-851's review): `deny` above runs under default
# features. `python-symbols` is now default (this port), so `deny` alone
# already covers `tree-sitter-python`; `tree-sitter-typescript` — a new
# `Cargo.lock` entry since PLAT-851, locked regardless of which feature
# activates it (every optional dependency is locked up front to keep the
# lock stable across feature combinations) — is still never activated by any
# gate, only present. `--features typescript-symbols` (added to the default
# set, not replacing it) is what makes `cargo deny`'s own dependency
# resolution see it as *activated*, which is what its license check reads
# (mirrors `crates/quire-code-extraction/tests/dependency_boundary.rs`'s own
# `cargo_metadata()` reasoning for the equivalent problem).
#
# Deliberately NOT `--all-features`: that also activates this crate's
# unrelated `python` (PyO3 bindings) feature, which pulls
# `pyo3-build-config` -> `target-lexicon`, licensed `Apache-2.0 WITH
# LLVM-exception` — a real, pre-existing gap unrelated to either grammar,
# not something this ticket's own CI leg should surface as if it were.
# Observed directly: `--all-features` fails on exactly that package;
# `--features typescript-symbols` (default features + it) does not.
# Additive: `deny` above is unchanged and still runs, so this never narrows
# what was already checked.
.PHONY: deny-grammars
deny-grammars:
	$(CARGO) deny --locked --features typescript-symbols check licenses

.PHONY: cargo-audit
cargo-audit:
	$(CARGO) audit

# NFR-010: the public API against the last release tag. Run by hand by the
# person who cuts a release; needs cargo-semver-checks.
.PHONY: semver-check
semver-check:
	@tag=$$(git describe --tags --abbrev=0 --match 'v[0-9]*') || exit 1; \
	echo "semver-check: public API against $$tag"; \
	$(CARGO) semver-checks check-release -p quire-rs --baseline-rev "$$tag"

.PHONY: audit-property
audit-property:
	bash scripts/check_property_purity.sh

.PHONY: audit-static
# GLOBS, and the help text has said so since before it was true.
#
# This target ENUMERATED seven scripts. CR-124 asserted it "runs every
# scripts/audits/*.sh"; it never did, so the gate answering the outside
# review's [P1] sat in the tree unrun from the commit that added it until #353
# added an eighth line by hand. The eighth line fixed one instance of a rule
# that had none.
#
# So the list is gone. A new `scripts/audits/*.sh` now runs because it exists,
# not because somebody remembered. An EMPTY glob is a hard failure: a loop over
# no scripts exits 0 and looks exactly like every audit passing, which is the
# defect one level up from the one this replaces.
audit-static:
	@scripts=$$(ls scripts/audits/*.sh 2>/dev/null); \
	if [ -z "$$scripts" ]; then \
	  echo "audit-static: no scripts/audits/*.sh found — refusing to pass on an empty set" >&2; \
	  exit 1; \
	fi; \
	for s in $$scripts; do \
	  echo "bash $$s"; \
	  bash "$$s" || exit 1; \
	done

# =============================================================================
# Hardening (on demand; no schedule runs them)
# =============================================================================

# miri target retired — ADR 0006 (first-party UB is compile-impossible via
# forbid(unsafe_code); dependency advisories via cargo-audit; the concurrent body cache via TSAN).

# cargo-mutants builds and tests a copy of the tree, where the relative
# provider defaults below name nothing, so hand it absolute roots.
MUTANTS_PROVIDERS = VALIDATION_PROCESS_ROOT="$(abspath $(VALIDATION_PROCESS_ROOT))" VALIDATION_ISO_ROOT="$(abspath $(VALIDATION_ISO_ROOT))"

.PHONY: mutants
mutants:
	@echo "Mutation results: $(MUTANTS_OUTPUT_DIR)"
	@mutation_jobs="$${CARGO_BUILD_JOBS:-2}"; \
	  echo "Mutation worker jobs: $$mutation_jobs"; \
	  mkdir -p "$(MUTANTS_OUTPUT_DIR)"; \
	  $(MUTANTS_PROVIDERS) CARGO_BUILD_JOBS=1 RUST_TEST_THREADS=1 $(CARGO) mutants -p quire-rs --jobs="$$mutation_jobs" --file 'src/parser/**' --file 'src/extract/**' --file src/corpus/resolve.rs --cargo-arg=--locked --output "$(MUTANTS_OUTPUT_DIR)"

# There are no applicable ignored tests for the local git/SSH/gitsign,
# Syft, OSV-Scanner, or Z3/cvc5 real-tool lane in this repository. Retain that
# non-execution as a Quoin run entry, then return 77 so an empty lane cannot
# pass.
.PHONY: real-tool-test
real-tool-test:
	@set -eu; \
	  results=$$(mktemp); \
	  trap 'rm -f "$$results"' EXIT; \
	  printf '%s\n' '{"entries":[{"symbol":"real-tool-tests","outcome":"error","config":{"execution_state":"not-executed","reason":"no-applicable-ignored-real-tool-tests"}}]}' > "$$results"; \
	  $(QUOIN) evidence record --suite SUITE-004 --tool 'make $(MAKE_VERSION)' \
	    --adapter entries --results "$$results" --kind Integration --repo .; \
	  echo "real-tool-test: recorded not-executed result; no applicable tests"; \
	  exit 77

# agent-ix/quoin#48 pilot: mutation-score one requirement instead of the whole
# crate. The file set is *computed*, not guessed — `mutants_scope` resolves
# `FR → {AC} → {TC} → {file}` through the module's declared reference columns
# (FR-049/FR-050) and the FR-051 `verifies` relations.
#
# Two hops, not one: `verifies` binds symbols to **TC** ids, so the
# requirement→test edge lives in the Test Matrix and cannot be read off the
# symbol graph alone.
#
# Usage: make mutants-fr FR=FR-026
# Narrow the test run with MUTANTS_ARGS, e.g. the PLAT-1799 focused oracle:
#   make mutants-fr FR=FR-078 MUTANTS_ARGS='-- --lib --test it tc1799'
# `--lib` is required: the helper unit tests live in src/evidence.rs and `--test it`
# alone never runs them against a mutant.
.PHONY: mutants-fr
mutants-fr:
	@test -n "$(FR)" || { echo "usage: make mutants-fr FR=FR-026" >&2; exit 2; }
	@files=$$($(CARGO) run --locked --release --quiet --example mutants_scope -- $(FR) --files-only); \
	if [ -z "$$files" ]; then \
	  echo "$(FR): no mutable file in the traced set — nothing to mutate." >&2; \
	  $(CARGO) run --locked --release --quiet --example mutants_scope -- $(FR) >&2; \
	  exit 1; \
	fi; \
	echo "$(FR) mutation scope:"; echo "$$files" | sed 's/^/  /'; \
	args=""; for f in $$files; do args="$$args --file $$f"; done; \
	mkdir -p "$(MUTANTS_OUTPUT_DIR)"; \
	$(MUTANTS_PROVIDERS) $(CARGO) mutants -p quire-rs $$args --cargo-arg=--locked --output "$(MUTANTS_OUTPUT_DIR)/$(FR)" $(MUTANTS_ARGS)

.PHONY: mutants-scope
mutants-scope:
	@test -n "$(FR)" || { echo "usage: make mutants-scope FR=FR-026" >&2; exit 2; }
	@$(CARGO) run --locked --release --quiet --example mutants_scope -- $(FR)

# =============================================================================
# Perf gates (Task 014, NFR-001/002/007/015)
# =============================================================================

.PHONY: perf-baseline
perf-baseline:
	$(CARGO) bench --bench parse --bench load --bench load_repo -- --save-baseline main

.PHONY: perf-check
perf-check:
	$(CARGO) bench --bench parse --bench load --bench load_repo -- --baseline main
	$(CARGO) bench --bench deep_nesting
	$(CARGO) run --locked -p quire-bench --bin quire-perf-gate

.PHONY: perf-gate
perf-gate:
	$(CARGO) run --locked -p quire-bench --bin quire-perf-gate

.PHONY: fuzz
fuzz:
	@if ! rustup toolchain list | grep -q nightly; then \
		echo "fuzz: nightly toolchain not installed. Run: rustup toolchain install nightly && cargo install cargo-fuzz"; \
		exit 1; \
	fi
	@targets=$$($(CARGO) fuzz list) || exit 1; \
	test -n "$$targets" || { echo "fuzz: cargo fuzz lists no target"; exit 1; }; \
	for t in $$targets; do \
		echo "==> fuzzing $$t for 60s"; \
		$(CARGO) +nightly fuzz run $$t -- -max_total_time=60 $(FUZZ_LIMITS) || exit $$?; \
	done

# =============================================================================
# Composite
# =============================================================================

.PHONY: loom
loom:
	RUSTFLAGS="--cfg loom" cargo test --locked --test concurrency

.PHONY: kani
kani: ## Bounded proofs (NFR-022); needs cargo-kani
	@mkdir -p target
	$(CARGO) kani --lib > target/kani.log 2>&1 || { cat target/kani.log; exit 1; }
	@awk '/^Checking harness|^VERIFICATION|Verification Time/ { print } \
		/cover properties satisfied/ { print; if ($$2 != $$4) missed = 1 } \
		END { if (missed) print "kani: a cover is not reached"; exit missed }' target/kani.log

.PHONY: sanitize
sanitize:
	@echo "TSAN + ASAN on the rayon walk and Python bindings (NFR-018). Needs nightly + rust-src."
	@# Pin RUSTC to nightly: a stable rustc on PATH (e.g. homebrew) would
	@# reject the -Zsanitizer probe otherwise.
	NRUSTC=$$(rustup which --toolchain nightly rustc); TGT=$$(rustc -vV | sed -n 's/host: //p'); \
	RUSTC=$$NRUSTC RUSTFLAGS="-Zsanitizer=thread" rustup run nightly cargo test --locked \
		-Z build-std --target $$TGT --test corpus_concurrency
	NRUSTC=$$(rustup which --toolchain nightly rustc); TGT=$$(rustc -vV | sed -n 's/host: //p'); \
	RUSTC=$$NRUSTC RUSTFLAGS="-Zsanitizer=address" rustup run nightly cargo test --locked \
		-Z build-std --target $$TGT --test corpus_concurrency
	python3 -m venv .venv
	.venv/bin/python -m pip install --require-hashes -r requirements/ci.txt
	.venv/bin/python -m pip install maturin==1.13.3
	TGT=$$(rustc -vV | sed -n 's/host: //p'); \
	CARGO_TARGET_DIR=target/sanitize-tsan \
	CARGO_TARGET_X86_64_UNKNOWN_LINUX_GNU_RUSTFLAGS="-Zsanitizer=thread" \
	RUSTUP_TOOLCHAIN=nightly .venv/bin/maturin develop --locked --features python \
		--target $$TGT -Z build-std
	TSAN_RUNTIME=$$(gcc -print-file-name=libtsan.so); \
	LD_PRELOAD=$$TSAN_RUNTIME TSAN_OPTIONS=halt_on_error=1 \
		.venv/bin/python -m pytest tests/python/test_fr023_gil.py \
		-k test_two_python_threads_stress_load_repo_under_tsan -q
	TGT=$$(rustc -vV | sed -n 's/host: //p'); \
	CARGO_TARGET_DIR=target/sanitize-asan \
	CARGO_TARGET_X86_64_UNKNOWN_LINUX_GNU_RUSTFLAGS="-Zsanitizer=address" \
	RUSTUP_TOOLCHAIN=nightly .venv/bin/maturin develop --locked --features python \
		--target $$TGT -Z build-std
	ASAN_RUNTIME=$$(gcc -print-file-name=libasan.so); \
	LD_PRELOAD=$$ASAN_RUNTIME ASAN_OPTIONS=detect_leaks=1:halt_on_error=1 \
	PYTHONMALLOC=malloc \
	PYTHONPATH=tests/python .venv/bin/python -m pytest \
		-p lsan_before_exit tests/python/test_bindings.py \
		-k 'parse_document_returns_structured_object or extract_envelope_returns_extraction_and_edges or extract_frontmatter_returns_dict_or_none or binding_returns_materialized_values_without_python_json_reparse' -q

# The corpus-scale benchmark (quire-rs#231, CR-099).
#
# Ratchet, not threshold: a run may only match-or-beat the checked-in value,
# and lowering one requires `bench-update` plus a written justification in the
# PR. A hand-picked threshold invites the number to be tuned to it, which is
# how `ac:unclassifiable` came to pass 99.2% of corpus cells (CR-019).
#
# Needs `quire` on PATH and a module; a corpus entry that cannot be read is
# SKIPPED loudly, never scored 0 — a missing corpus scored as zero is the
# silent-zero defect this benchmark exists to catch.
BENCH_MODULE ?= ../spec-artifacts-process/spec_artifacts_process
.PHONY: bench
bench:
	$(CARGO) run --locked -p quire-bench --bin quire-bench -- --module "$(BENCH_MODULE)"

# Deliberate regeneration. The diff belongs in the pull request.
.PHONY: bench-update
bench-update:
	$(CARGO) run --locked -p quire-bench --bin quire-bench -- --update --module "$(BENCH_MODULE)"

.PHONY: measurement-collection
measurement-collection:
	test -n "$(OUTPUT)" || { echo "OUTPUT= is required"; exit 1; }
	$(CARGO) run --locked -p quire-bench --bin quire-measurements -- --consumer "$(QUIRE_CLI)" --module "$(BENCH_MODULE)" --output "$(OUTPUT)"

# The #212 gate: the engine under test validates its own spec/ tree. PR #204
# corrupted a hand-kept spec table, every target below stayed green, and the
# corruption shipped — nothing here ever ran structural
# validation against this repo's own spec tree. Runs the working-tree engine
# (cargo run --example), never an installed `quire` CLI, which lags the branch
# under test. The two schema-provider repositories are independent executable
# inputs: accepting their ambient installed versions made this gate change
# meaning without a Quire commit. The Rust validation example loads exactly
# those two modules through the registry's closed-set API.
# The Phase-7 assurance documents are named one-by-one in the governed
# exclusion file; no new or renamed document can disappear from validation.
#
# Minimum to run from a plain checkout or worktree: a checkout of each provider
# repository on its `main` branch (CI does exactly this), passed as
#   make validate VALIDATION_PROCESS_ROOT=<path> VALIDATION_ISO_ROOT=<path>
# The `../spec-artifacts-*` defaults only resolve for a sibling checkout, not
# from a `worktrees/` subdirectory. A provider archetype that fails to load
# aborts the run with that archetype's load reason.
VALIDATION_PROCESS_ROOT ?= ../spec-artifacts-process
VALIDATION_ISO_ROOT ?= ../spec-artifacts-iso
.PHONY: validate
validate:
	cargo run --locked --quiet --example spec_validate -- \
		--process-root "$(VALIDATION_PROCESS_ROOT)" \
		--iso-root "$(VALIDATION_ISO_ROOT)" \
		--severity trace:feature-without-risk-rating=error

# FR-066: explicit, manually invoked census. The caller supplies a bounded
# corpus root; this target is not a CI prerequisite.
CENSUS_ROOT ?=
CENSUS_MODULE ?=
CENSUS_CONSUMER ?= ../quire-cli
.PHONY: census
census:
	@test -n "$(CENSUS_ROOT)" -a -n "$(CENSUS_MODULE)" || \
		{ echo "set CENSUS_ROOT and CENSUS_MODULE to scoped inputs" >&2; exit 2; }
	python3 scripts/gap_census.py --root "$(CENSUS_ROOT)" \
		--consumer "$(CENSUS_CONSUMER)" --module "$(CENSUS_MODULE)"

QUIRE_CLI ?= ../quire-cli

.PHONY: corpus-recall-update
corpus-recall-update:
	UPDATE_CORPUS_RECALL=1 CARGO_TARGET_DIR=target cargo test --locked --test it corpus_recall::

.PHONY: ci
# NFR-021-AC-2: the semantic resolver runs from the embedded bundle,
# so the wasm feature build (no filesystem `$ref` resolution) must keep
# compiling. Needs `rustup target add wasm32-unknown-unknown`.
.PHONY: check-wasm
check-wasm:
	CARGO_TARGET_DIR=target/wasm-check $(CARGO) check --locked --target wasm32-unknown-unknown --no-default-features --features wasm --quiet
	$(CARGO) test --locked --no-default-features --features wasm --quiet --test it -- semantic_contract:: semantic_properties:: semantic_clauses:: semantic_surface:: semantic_relations::

ci: release-evidence-preflight fmt-check lint check-python check-python-symbols check-typescript-symbols check-shell-symbols check-no-adapters check-wasm check-tools test test-c-family test-ada test-csharp test-java test-go deny deny-grammars audit-property audit-static validate

# =============================================================================
# Python wheel / sdist
# =============================================================================

.PHONY: wheel
wheel:
	maturin build --release --features python --out dist

.PHONY: sdist
sdist:
	maturin sdist --out dist

.PHONY: pytest
pytest:
	pytest tests/python/ -v

# The binding suite against the release wheel as it is distributed, wall-clock
# tests included. `make test` runs the rest against an extension built in place.
.PHONY: ci-python
ci-python: wheel
	pip install --force-reinstall --no-deps --no-index --find-links dist quire
	pytest tests/python/ -q

.PHONY: hardening
hardening: audit-static cargo-audit mutants fuzz loom sanitize
