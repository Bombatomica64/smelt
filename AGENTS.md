Only what the repository cannot tell you.

The bar for every design decision: what would a team of engineers write if they ported this codebase to Rust by hand?
Details: `README.md`, "North star". When a value may be erased: `docs/zero-avoidable-erasure.md`.

## How Lorenzo wants it
- Never reject or descope a feature without asking first, however hard it is. A "not supported" diagnostic is a rejection.
- No special cases: every rule is general, except for test functions (`describe`, `expect`, ...).
- Prefer a well-known Rust library to custom machinery when a codegen feature outgrows its code.
- A change to a rule by which a prover decides a fact comes with an AnTT proof: `docs/antt-proofs.md`.
- After fixing `deslop-please` findings, show the structure before and after.
- Commit and push each finished feature without being asked.

## Traps
- At most two Cargo builds at once, a third only with 15 GB of memory available, counting subagents and other
  sessions: the machine is shared.
- Locally run `scripts/check.sh` (`--ts` skips Python) and the tests near the change. Leave `--full` to CI: it takes hours here.
- `corgi` for check, clippy and `corgi build --bin smelt`; plain `cargo test` for tests that build generated crates.
- After a rebase, diff `crates/smelt-transpiler/tests/node_parity_tests.rs` against main: git merges tests appended at its
  end into each other without a conflict.
- Adding `run-regressions` cancels the pull request's own CI run. Let the full run it starts finish, then rerun the
  cancelled one; rerunning earlier cancels the full run. A push to a labelled PR runs everything directly.
