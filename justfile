smelt := "RUSTFLAGS='-Awarnings' cargo run -q -p smelt-transpiler --"
module_demo := ".tmp_module_demo"

# Run a test for a given directory (e.g. examples/typescript/end-to-end/01_number)
test dir:
	@echo "Testing {{dir}}..."
	@echo "# Test Output for {{dir}}" > output.md
	@echo "## MIR" >> output.md
	@echo '```text' >> output.md
	@if [ -f {{dir}}/input.ts ]; then {{smelt}} dump-mir {{dir}}/input.ts >> output.md; else {{smelt}} dump-mir {{dir}}/input.py >> output.md; fi
	@echo '```' >> output.md
	@echo "" >> output.md
	@echo "## Generated Rust Code" >> output.md
	@echo '```rust' >> output.md
	@rm -rf .tmp_test && mkdir -p .tmp_test/src
	@if [ -f {{dir}}/input.ts ]; then cp {{dir}}/input.ts .tmp_test/src/main.ts && entry='src/main.ts'; else cp {{dir}}/input.py .tmp_test/src/main.py && entry='src/main.py'; fi; printf '%s\n' '[project]' 'name = "test-app"' 'version = "0.1.0"' '' '[sources]' "entries = [\"$entry\"]" '' '[output]' 'target = "./dist"' 'crate-name = "test_app"' 'build = true' '' '[runtime]' 'clone-strategy = "aggressive"' > .tmp_test/Smelt.toml
	@{{smelt}} --manifest-path .tmp_test/Smelt.toml build
	@cat .tmp_test/dist/src/main.rs >> output.md
	@echo '```' >> output.md
	@echo "" >> output.md
	@echo "## Execution Output" >> output.md
	@echo '```text' >> output.md
	@cargo run -q --manifest-path .tmp_test/dist/Cargo.toml >> output.md 2>&1 || true
	@echo '```' >> output.md
	@rm -rf .tmp_test
	@echo "Done! Check output.md"

# Format everything
fmt:
	cargo fmt --all

# Lint everything
lint:
	cargo clippy --all-targets

# Run tests
test-all:
	cargo test

# Run the slow compile-the-output codegen tier (emits crates and runs cargo check)
test-compile-corpus:
	cargo test -p smelt-codegen-rust --test compile_corpus -- --ignored

# Run just the rescued callback-generics fixture corpus (see
# crates/smelt-codegen-rust/tests/fixtures/callback_generics/README.md)
test-callback-generics-fixtures:
	cargo test -p smelt-codegen-rust --test compile_corpus -- --ignored callback_generics_fixtures_compile

# Run the fast tier of the generated callback-generics shape grid: a pairwise
# covering subset of the enumerated shape space (see
# crates/smelt-codegen-rust/tests/shape_grid.rs). ~95s; this is the per-PR tier.
test-shape-grid:
	cargo test -p smelt-codegen-rust --test shape_grid -- --ignored shape_grid_fast

# Run the WHOLE generated shape grid (every legal shape, ~10 min). Nightly tier.
test-shape-grid-full:
	cargo test -p smelt-codegen-rust --test shape_grid -- --ignored shape_grid_full

# Write every generated shape-grid program to a directory without compiling any
# of them, for review or for `tsc --strict --noEmit`.
dump-shape-grid dir:
	SMELT_GRID_DUMP={{dir}} cargo test -p smelt-codegen-rust --test shape_grid grid_is_enumerable

# Run the focused module-linking and stub-generation tests
test-modules:
	cargo test -p smelt-transpiler --test cli hir_cli_core_tests::check_emits_typescript_declaration_stubs_for_linked_modules
	cargo test -p smelt-transpiler --test cli hir_cli_core_tests::check_emits_python_stubs_for_linked_modules

# Try mixed TypeScript -> Python module linking, build the generated crate, and run it
try-modules:
	@rm -rf {{module_demo}}
	@mkdir -p {{module_demo}}/src
	@printf '%s\n' '[project]' 'name = "cross-run"' 'version = "0.1.0"' '' '[sources]' 'entries = ["src/math.ts", "src/main.py"]' '' '[output]' 'target = "./dist"' 'crate-name = "cross_run"' 'build = true' '' '[runtime]' 'clone-strategy = "aggressive"' > {{module_demo}}/Smelt.toml
	@printf '%s\n' 'export function add(a: number, b: number): number {' '  return a + b;' '}' > {{module_demo}}/src/math.ts
	@printf '%s\n' 'from math import add' 'result: float = add(2.0, 3.0)' 'print(result)' > {{module_demo}}/src/main.py
	@{{smelt}} --manifest-path {{module_demo}}/Smelt.toml build
	@echo "== Generated stubs =="
	@find {{module_demo}}/src \( -name '*.d.ts' -o -name '*.pyi' \) -maxdepth 1 -print -exec sed -n '1,80p' {} \;
	@echo "== Generated Rust output =="
	@cargo run -q --manifest-path {{module_demo}}/dist/Cargo.toml
	@echo "Demo left in {{module_demo}}"

# Dump HIR for the current async TypeScript examples.
try-async-hir:
	@echo "== Async function example =="
	@{{smelt}} dump-hir examples/typescript/hir/09_async_function.ts
	@echo ""
	@echo "== Async class method example =="
	@{{smelt}} dump-hir examples/typescript/hir/10_async_class_method.ts

# Remove generated module-linking demo files
clean-modules:
	rm -rf {{module_demo}}

# Generate workspace coverage artifacts and refresh README coverage section
coverage:
	@rustup component add llvm-tools-preview
	@rustup toolchain install nightly --component llvm-tools-preview
	@cargo install cargo-llvm-cov --locked || true
	@cargo +nightly llvm-cov --workspace --branch --lcov --output-path lcov.info
	@cargo +nightly llvm-cov report --branch --json --summary-only --output-path coverage-summary.json
	@bash scripts/coverage_badge.sh lcov.info coverage.svg coverage-summary.json
	@python3 scripts/update_readme_coverage.py coverage-summary.json README.md lcov.info
	@echo "Coverage artifacts updated: lcov.info, coverage-summary.json, coverage*.svg, README.md"

# Run coverage crate-by-crate and emit one LCOV file per crate in coverage-by-crate/
coverage-crates:
	@rustup component add llvm-tools-preview
	@rustup toolchain install nightly --component llvm-tools-preview
	@cargo install cargo-llvm-cov --locked || true
	@mkdir -p coverage-by-crate
	@for crate in $(cargo metadata --format-version 1 --no-deps | python3 -c 'import json,sys; d=json.load(sys.stdin); ids=set(d["workspace_members"]); print(" ".join(sorted(p["name"] for p in d["packages"] if p["id"] in ids)))'); do \
	  echo "== coverage for $crate =="; \
	  cargo +nightly llvm-cov -p "$crate" --branch --lcov --output-path "coverage-by-crate/$crate.lcov.info"; \
	done
	@echo "Per-crate LCOV files written to coverage-by-crate/"

# Benchmarks (benchmarks/README.md): transpile remeda + es-toolkit, run the 32 Node/Bun vs
# Rust cases `repeats` times (best of each side), and print them against the
# committed baseline. Fails on a checksum mismatch or a missing case, never on speed.
bench repeats="7":
	python3 benchmarks/prepare.py
	python3 benchmarks/run.py --repeats {{repeats}} --out benchmarks/results/latest.json
	python3 benchmarks/compare.py

# Make the last `just bench` run the committed baseline and regenerate RESULTS.md.
bench-baseline:
	cp benchmarks/results/latest.json benchmarks/results/results.json
	python3 benchmarks/report.py
