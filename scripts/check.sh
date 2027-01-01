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
    # `smelt-py-types` always depends on ty, so it has to be left out by name. corgi has
    # no `--exclude`: name the others.
    flags=(--lib --no-default-features)
    while read -r package; do
      flags+=(-p "$package")
    done < <(cargo metadata --no-deps --format-version 1 | python3 -c '
import json, sys
for package in json.load(sys.stdin)["packages"]:
    if package["name"] not in ("smelt-py-types", "smelt-frontend-py"):
        if any("lib" in target["kind"] for target in package["targets"]):
            print(package["name"])')
    [ "${#flags[@]}" -gt 2 ] || exit 1
    ;;
  --full)
    messages=$(mktemp)
    trap 'rm -f "$messages"' EXIT
    status=0
    cargo clippy --workspace --all-targets --keep-going --message-format=json >"$messages" || status=$?
    python3 scripts/check_clippy_ratchet.py --baseline blocker-logs/clippy-baseline.json \
      --messages "$messages" --cargo-status "$status"
    python3 scripts/check_source_rules.py
    cargo test --workspace
    exit
    ;;
  *)
    echo "usage: scripts/check.sh [--ts|--full]" >&2
    exit 2
    ;;
esac

corgi check "${flags[@]}"
corgi clippy "${flags[@]}"
