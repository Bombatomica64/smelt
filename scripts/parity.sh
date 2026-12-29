#!/usr/bin/env bash
# The edit loop of the parity suites: rebuild `smelt`, then run a suite against it.
#
#   scripts/parity.sh [--ts] <suite> [test name filter or libtest option...]
#
#   suite  node_parity_tests, python_parity_tests or import_binding_tests
#   --ts   a TypeScript-only `smelt` (no ty or ruff), which links faster
#
# The suites build from `smelt-parity-tests`, which does not depend on the compiler,
# so an edit to it rebuilds `smelt` alone. `cargo test -p smelt-transpiler`, which
# CI runs, builds the same files as targets of the compiler's own package.
#
# SMELT_BIN names a `smelt` that is already built, by a faster toolchain for
# example; the suites refuse one older than its sources. SMELT_CARGO replaces
# `cargo`, for example with a wrapper that queues builds.
set -euo pipefail
cd "$(dirname "$0")/.."

read -ra cargo <<<"${SMELT_CARGO:-cargo}"
features=()
if [ "${1:-}" = --ts ]; then
  features=(--no-default-features)
  shift
fi
case "${1:-}" in
  python_parity_tests)
    [ ${#features[@]} -eq 0 ] || { echo "parity.sh: python_parity_tests needs the Python frontend; drop --ts" >&2; exit 2; } ;;
  node_parity_tests | import_binding_tests) ;;
  *) sed -n '2,/^set -/{/^set -/d;s/^# \{0,1\}//p}' "$0" >&2; exit 2 ;;
esac
suite=$1
shift

if [ -z "${SMELT_BIN:-}" ]; then
  "${cargo[@]}" build -p smelt-transpiler --bin smelt "${features[@]}"
  SMELT_BIN=${CARGO_TARGET_DIR:-target}/debug/smelt
fi
SMELT_BIN=$(realpath "$SMELT_BIN")
export SMELT_BIN
"${cargo[@]}" test -p smelt-parity-tests --features standalone --test "$suite" -- "$@"
