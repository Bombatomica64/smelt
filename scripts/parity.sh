#!/usr/bin/env bash
# The edit loop of the parity suites: rebuild `smelt`, then run a suite against it.
#
#   scripts/parity.sh <suite> [test name filter or libtest option...]
#   scripts/parity.sh changed [--list | --all]
#
#   suite    node_parity_tests, python_parity_tests, import_binding_tests, or cli: the
#            command-line tests
#   changed  what did my edit change? Generates the program of every test of the three
#            suites and looks it up among those that passed, on main or on this
#            machine. Of the tests whose program is not there it runs the fewest that
#            together have every piece of generated code no passed program had
#            (scripts/parity_pick.py). If those pass, it runs every other test whose
#            program holds an edited item of the runtime, which can be over a thousand:
#            run the tests of what you edited by name first, as in the first form.
#            SMELT_PARITY_SAMPLE is the most tests to run, if set. It exits with status 3
#            when tests are left out: those are not checked. Run it again for the next
#            ones, or with --all for all of them. --list only prints the tests.
#
# The suites build from `smelt-parity-tests`, which does not depend on the compiler,
# so an edit to it rebuilds `smelt` alone. `cargo test -p smelt-transpiler`, which
# CI runs, builds the same files as targets of the compiler's own package.
#
# SMELT_BIN names a `smelt` that is already built, by a faster toolchain for
# example; the suites refuse one older than its sources. With SMELT_RUNTIME_DIR set to
# crates/smelt-runtime/src/runtime, an edit there needs no rebuild of that `smelt`.
# SMELT_CARGO replaces `cargo`, for example with a wrapper that queues builds.
set -euo pipefail
cd "$(dirname "$0")/.."

read -ra cargo <<<"${SMELT_CARGO:-cargo}"
suites=(node_parity_tests python_parity_tests import_binding_tests)
usage() { sed -n '2,/^set -/{/^set -/d;s/^# \{0,1\}//p}' "$0" >&2; exit 2; }
case "${1:-}" in
  node_parity_tests | python_parity_tests | import_binding_tests | cli) suites=("$1") ;;
  changed) case "${2:-}" in "" | --list | --all) ;; *) usage ;; esac ;;
  *) usage ;;
esac

if [ -z "${SMELT_BIN:-}" ]; then
  # `changed` generates every program: barely optimized, `smelt` does that several
  # times faster, which repays its slower rebuild. A few named tests do not.
  level=0
  if [ "$1" = changed ]; then level=1; fi
  "${cargo[@]}" build --config "profile.dev.opt-level=$level" -p smelt-transpiler --bin smelt
  SMELT_BIN=${CARGO_TARGET_DIR:-target}/debug/smelt
fi
SMELT_BIN=$(realpath "$SMELT_BIN")
export SMELT_BIN
run_tests() {
  "${cargo[@]}" test -p smelt-parity-tests --features standalone --no-fail-fast "${suites[@]/#/--test=}" -- "$@"
}
if [ "$1" != changed ]; then
  shift
  run_tests "$@"
  exit
fi

# What passed on main, as its last CI run that this checkout contains recorded it.
known_on_main() {
  local run sha dir=$PWD/target/parity
  while read -r run sha; do
    git merge-base --is-ancestor "$sha" HEAD 2>/dev/null || continue
    if [ ! -f "$dir/$sha.txt" ]; then
      gh run download "$run" -p 'parity-keys-*' -D "$dir/$sha" >&2 || return 0
      python3 scripts/parity_manifest.py merge --out "$dir/$sha.txt" "$dir/$sha"/*/*.txt >&2
      # Runs from before there were pieces have none.
      find "$dir/$sha" -name '*.pieces' -exec sort -u -o "$dir/$sha.pieces" {} +
    fi
    echo "$dir/$sha.txt"
    return
  done < <(gh run list --workflow ci.yml --branch main --event push --status success \
    --json databaseId,headSha --jq '.[] | "\(.databaseId) \(.headSha)"')
}

if [ -z "${SMELT_PARITY_MANIFEST_READ:-}" ]; then
  SMELT_PARITY_MANIFEST_READ=$(known_on_main) || true
fi
export SMELT_PARITY_MANIFEST_READ
log=$(mktemp)
trap 'rm -f "$log" "$log.err" "$log.new" "$log.pick"' EXIT
# Apart, since a message in the middle of a result line hides that result.
SMELT_PARITY_KNOWN_ONLY=1 SMELT_PARITY_NEW_PIECES=$log.new run_tests >"$log" 2>"$log.err" || true
total() { grep '^test result:' "$log" | grep -o "[0-9]* $1;" | awk '{ sum += $1 } END { print sum + 0 }'; }
touch "$log.new"
# A test may fail for another reason than its program, such as an error of its own.
mapfile -t failed < <(sed -n 's/^test \(.*\) \.\.\. FAILED$/\1/p' "$log" | sort)
mapfile -t changed < <({ printf '%s\n' "${failed[@]}"; cut -d ' ' -f 1 "$log.new"; } | sed '/^$/d' | sort -u)
count=${#changed[@]}
if [ "$(grep -c '^test result:' "$log")" -ne "${#suites[@]}" ] || [ "$(total failed)" -ne "${#failed[@]}" ]; then
  cat "$log.err" "$log" >&2
  exit 1
fi
# The harness's own unit tests read manifests too; only this one's message is news.
grep -F "[parity-cache] manifest $SMELT_PARITY_MANIFEST_READ " "$log.err" | sort -u >&2 || true
echo "looked at ${suites[*]}; no other suite, such as typescript_specialization_parity"
echo "$count tests with a program not known to pass; $(($(total passed) + ${#failed[@]} - count)) tests with none"
[ "$count" -gt 0 ] || exit 0
if [ "${2:-}" = --list ]; then
  printf '%s\n' "${changed[@]}"
  exit
fi

picked=("${changed[@]}") after=()
if [ "${2:-}" != --all ]; then
  python3 scripts/parity_pick.py "$log.new" >"$log.pick"
  mapfile -t picked < <({ printf '%s\n' "${failed[@]}"; sed '/^$/,$d' "$log.pick"; } | sed '/^$/d' | awk '!seen[$0]++')
  mapfile -t after < <(sed '1,/^$/d' "$log.pick" | grep -vxFf <(printf '%s\n' "${picked[@]}") || true)
  # Every piece passed somewhere already: the first of the changed ones.
  if [ "${#picked[@]}" -eq 0 ]; then picked=("${changed[@]:0:24}"); fi
  most=${SMELT_PARITY_SAMPLE:-$count}
  picked=("${picked[@]:0:most}")
  after=("${after[@]:0:most-${#picked[@]}}")
fi
sample=$((${#picked[@]} + ${#after[@]}))
status=0
run_tests --exact "${picked[@]}" || status=$?
if [ "${#after[@]}" -gt 0 ]; then
  [ "$status" -eq 0 ] || { echo "stopped: ${#after[@]} more tests hold a runtime item you edited" >&2; exit "$status"; }
  echo "the runtime changed: ${#after[@]} more tests hold an edited item of it"
  run_tests --exact "${after[@]}" || status=$?
fi
if [ "$sample" -lt "$count" ]; then
  echo "NOT A FULL PASS: $((count - sample)) changed tests not run; run again for more, or with --all" >&2
  [ "$status" -ne 0 ] || status=3
fi
exit "$status"
