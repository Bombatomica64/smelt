#!/usr/bin/env bash
# The build and lint loop, so nobody has to remember the invocations.
#
#   scripts/check.sh          corgi check + clippy, library targets
#   scripts/check.sh --ts     the same, TypeScript path only (skips the Python stack)
#   scripts/check.sh --full   before a commit: clippy on every target against the
#                             ratchet (blocker-logs/clippy-baseline.json), then tests
#
# Builds go through corgi (https://corgi.build, `cargo install corgi-build`),
# which shares one cache across checkouts. `--full` uses plain cargo because the
# integration tests spawn cargo on generated crates, which corgi cannot do.
set -euo pipefail
cd "$(dirname "$0")/.."

flags=(--workspace --lib)
case "${1:-}" in
  "") ;;
  --ts)
    # Keep `ts7`: plain `--no-default-features` also drops the TypeScript checker,
    # and the resulting `smelt` refuses every TypeScript build as unverified.
    # `smelt-py-types` always depends on ty, so it has to be excluded by name.
    flags+=(--exclude smelt-py-types --exclude smelt-frontend-py
      --no-default-features --features smelt-transpiler/ts7)
    ;;
  --full)
    messages=$(mktemp)
    trap 'rm -f "$messages"' EXIT
    status=0
    cargo clippy --workspace --all-targets --keep-going --message-format=json >"$messages" || status=$?
    python3 scripts/check_clippy_ratchet.py --baseline blocker-logs/clippy-baseline.json \
      --messages "$messages" --cargo-status "$status"
    python3 scripts/check_source_rules.py
    cargo test
    exit
    ;;
  *)
    echo "usage: scripts/check.sh [--ts|--full]" >&2
    exit 2
    ;;
esac

corgi check "${flags[@]}"
corgi clippy "${flags[@]}"
