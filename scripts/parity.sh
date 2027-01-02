#!/usr/bin/env bash
# The edit loop of the parity suites: rebuild `smelt`, then run a suite against it.
#
#   scripts/parity.sh <suite> [test name filter or libtest option...]
#   scripts/parity.sh changed [--list | --all]
#
#   suite    node_parity_tests, python_parity_tests, import_binding_tests, or cli: the
#            command-line tests
#   changed  did my edit break a test? Runs the tests of the three suites that an edit
#            can concern, on this machine or since main last passed, and no other:
#            - an edit of the runtime concerns the programs that ran the edited code.
#              Main's CI records what each program ran, and so does each run here
#              (crates/smelt-parity-tests, "Which tests an edit of the runtime
#              concerns"). The edited runtime is also compiled in each combination of
#              items a program can need.
#            - for an edit of anything else, every program is generated and looked up
#              among those that passed. Of the ones not there it runs the fewest that
#              together have every piece of generated code no passed program had
#              (scripts/parity_pick.py).
#            It says how many tests that is and why. SMELT_PARITY_SAMPLE is the most to
#            run, if set, and SMELT_PARITY_SECONDS how long the tests may take: it then runs
#            them in batches, in a shuffled order if only the runtime changed. It exits with
#            status 3 when something is left out: that is not checked. Run it again for the
#            next ones, or with --all for all of them.
#            --list only prints the tests. CI runs every test, whatever this one says.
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

runtime=crates/smelt-runtime/src/runtime
# `smelt` reads the runtime where it is, so an edit there needs no rebuild of it.
if [ "$1" = changed ]; then export SMELT_RUNTIME_DIR=${SMELT_RUNTIME_DIR:-$PWD/$runtime}; fi
# Whether `smelt` was built from every source but the runtime as it is now.
current() {
  local source bin=${CARGO_TARGET_DIR:-target}/debug/smelt
  [ -f "$bin.d" ] || return 1
  for source in $(sed 's/^[^:]*: //' "$bin.d"); do
    case "$source" in "$PWD/$runtime/"*) ;; *) [ "$bin" -nt "$source" ] || return 1 ;; esac
  done
}
if [ -z "${SMELT_BIN:-}" ]; then
  # `changed` generates every program: barely optimized, `smelt` does that several
  # times faster, which repays its slower rebuild. A few named tests do not.
  level=0
  if [ "$1" = changed ]; then level=1; fi
  if [ "$1" != changed ] || ! current; then
    "${cargo[@]}" build --config "profile.dev.opt-level=$level" -p smelt-transpiler --bin smelt
  fi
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
      find "$dir/$sha" -name '*.records' -exec cat {} + >"$dir/$sha.records"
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
work=$(mktemp -d)
trap 'rm -rf "$log" "$log".* "$work"' EXIT
touch "$log.due" "$log.before" "$log.records" "$log.listed" "$log.run" "$log.asked" "$log.unbuilt"

# What each program ran, for the checkout it did so in: of the last check here, or of
# main. The first of them that only the runtime differs from, or else main's.
kept=$PWD/target/parity/checked
tree=$(cp "$(git rev-parse --git-path index)" "$log.index" && export GIT_INDEX_FILE=$log.index && git add -A && git write-tree)
other_edits() {
  git diff --name-only "$1" "$tree" -- . ":!$runtime" ':!crates/smelt-transpiler/tests/*.rs' ':!*.md' \
    ':!docs' ':!crates/smelt-parity-tests' ':!scripts' ':!.github' ':!*_tests.rs' ':!crates/*/src/tests' | grep -q .
}
# The tests that passed on the very files of now: some leave no record.
if [ "$(cat "$kept.tree" 2>/dev/null)" = "$tree" ]; then cat "$kept.passed" >"$log.before" 2>/dev/null || true; fi
main=$(basename "${SMELT_PARITY_MANIFEST_READ:-none}" .txt)
records='' base=''
for from in "$(cat "$kept.tree" 2>/dev/null || true) $kept.records" "$main target/parity/$main.records"; do
  if [ -s "${from#* }" ] && git cat-file -e "${from%% *}^{tree}" 2>/dev/null; then
    base=${from%% *} records=${from#* }
    other_edits "$base" || break
  fi
done
tool() { "${CARGO_TARGET_DIR:-target}/debug/runtime-edit" "$@"; }
only_runtime=
if [ -n "$base" ]; then
  "${cargo[@]}" build --quiet -p smelt-parity-tests --bin runtime-edit
  mkdir "$work/old"
  git archive "$base" "$runtime" crates/smelt-transpiler/tests | tar -x -C "$work/old"
  other_edits "$base" || only_runtime=1
fi
# Compiles the edited runtime, and prints the tests to build for what no need of it has.
compile_runtime() {
  [ -n "$base" ] || return 0
  tool checked "$work/old" "$PWD" >"$log.checked" || return 1
  # What no program of the last check had is still not compiled.
  if [ "$records" = "$kept.records" ]; then cat "$kept.unbuilt" >>"$log.checked" 2>/dev/null || true; fi
  python3 scripts/check_runtime_needs.py --since "$work/old/$runtime" --covering "$log.checked" >&2 || return 1
  tool holders "$records" "$log.unbuilt" <target/runtime-needs/left
}
seconds=${SMELT_PARITY_SECONDS:-}
if [ "${2:-}" = --all ]; then seconds=; fi
size=4 unrun=0
# How many tests to run next, by how long those before took: twice as many, if they fit.
next_size() {
  sed -n 's/^test result: .* finished in \([0-9.]*\)s$/\1/p' "$log.run" |
    awk -v seconds="$seconds" -v size="$size" -v ran="$(wc -l <"$log.asked")" '
      { used += $1 }
      END { fits = used ? int((seconds - used) * ran / used) : seconds ? 2 * size : 0
            # Cargo takes as long as a few tests do.
            print fits < 4 ? 0 : fits < 2 * size ? fits : 2 * size }'
}
# Runs the named tests. With a limit it does so in batches, since a suite runs its tests in
# the order of their names, and stops when the time is over or a batch fails.
check() {
  local status=0 batch
  while [ "$#" -gt 0 ] && [ "$status" -eq 0 ]; do
    if [ -n "$seconds" ]; then size=$(next_size); else size=$#; fi
    [ "$size" -gt 0 ] || break
    batch=("${@:1:size}")
    shift "${#batch[@]}"
    printf '%s\n' "${batch[@]}" >>"$log.asked"
    SMELT_PARITY_RECORDS=$log.records run_tests --exact "${batch[@]}" | tee -a "$log.run" || status=$?
  done
  unrun=$((unrun + $#))
  # Stopped by `timeout`, as a queue for builds may do: what has passed until then counts.
  if [ "$status" -eq 124 ] && [ -n "$seconds" ] && ! grep -q '^test .* \.\.\. FAILED$' "$log.run"; then
    unrun=$((unrun + $(printf '%s\n' "${batch[@]}" | grep -cvxFf <(passed) || true))) status=0 seconds=0
  fi
  if [ "$status" -ne 0 ] && [ "$unrun" -gt 0 ]; then echo "stopped: $unrun more tests not run" >&2; fi
  return "$status"
}
passed() { sed -n 's/^test \(.*\) \.\.\. ok$/\1/p' "$log.run"; }
# Ends the check; says what it left out, of the tests the edit concerns, $1 of which it did
# not choose, and of the code no program it knows has.
finish() {
  local left=$(($1 + unrun))
  if [ "$left" -gt 0 ] || [ -s "$log.unbuilt" ]; then
    sed 's/^/not compiled, as no known program calls it: /' "$log.unbuilt" >&2
    echo "NOT A FULL PASS: $left tests the edit concerns not run, $(wc -l <"$log.unbuilt") functions not compiled; for more tests run it again, or with --all" >&2
    exit 3
  fi
  echo "a full pass: no test the edit concerns is left"
  exit 0
}
keep() {
  [ -n "$base" ] || return 0
  # A test that was due and did not run loses its record, so the next run has it.
  cat "$log.built" "$log.due" >>"$log.asked"
  passed | tool renew "$still" "$log.records" "$log.asked" "$work/old" "$PWD" >"$log.kept"
  mv "$log.kept" "$kept.records"
  cp "$log.unbuilt" "$kept.unbuilt"
  cat "$log.before" <(passed) >"$kept.passed"
  echo "$tree" >"$kept.tree"
}

if [ -n "$only_runtime" ]; then
  run_tests --list 2>/dev/null | sed -n 's/: test$//p' | sort -u >"$log.all"
  tool pick "$records" "$work/old" "$PWD" < <(grep -vxFf "$log.before" "$log.all") >"$log.picked"
  cut -f 1 "$log.picked" >"$log.due"
  mapfile -t picked <"$log.due"
  count=${#picked[@]}
  echo "only the runtime changed: $count of $(wc -l <"$log.all") tests to run"
  cut -f 2 "$log.picked" | sort | uniq -c
  if [ "${2:-}" = --list ]; then
    printf '%s\n' "${picked[@]}"
    exit
  fi
  if [ "${2:-}" != --all ]; then picked=("${picked[@]:0:${SMELT_PARITY_SAMPLE:-$count}}"); fi
  left=$((count - ${#picked[@]}))
  compile_runtime >"$log.built"
  mapfile -t picked < <(printf '%s\n' "${picked[@]}" | cat "$log.built" - | sed '/^$/d' | awk '!seen[$0]++')
  still=$records status=0
  check "${picked[@]}" || status=$?
  keep
  [ "$status" -eq 0 ] || exit "$status"
  finish "$left"
fi

# Apart, since a message in the middle of a result line hides that result.
SMELT_PARITY_RECORDS=$log.listed SMELT_PARITY_KNOWN_ONLY=1 SMELT_PARITY_NEW_PIECES=$log.new run_tests >"$log" 2>"$log.err" || true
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
if [ -n "$base" ]; then
  still=$log.still
  tool renew "$records" "$log.listed" /dev/null "$work/old" "$PWD" </dev/null >"$still"
fi
if [ "${2:-}" = --list ]; then
  printf '%s\n' "${changed[@]}"
  exit
fi
compile_runtime >"$log.built"

picked=("${changed[@]}") after=()
if [ "${2:-}" != --all ]; then
  printf '%s\n' "${changed[@]}" | sed '/^$/d' >"$log.changed"
  printf '%s\n' "${failed[@]}" | sed '/^$/d' >"$log.failed"
  concerned=()
  if [ -n "$base" ]; then
    concerned=("$log.ran" "$log.ran_still")
    tool pick "$records" "$work/old" "$PWD" <"$log.changed" 2>/dev/null >"$log.ran"
    tool pick "$still" "$work/old" "$PWD" <"$log.changed" 2>/dev/null >"$log.ran_still"
  fi
  python3 scripts/parity_pick.py "$log.new" "$log.changed" "$log.failed" "${concerned[@]}" >"$log.pick"
  mapfile -t picked < <(sed -n 's/^first\t//p' "$log.pick")
  mapfile -t after < <(sed -n 's/^after\t//p' "$log.pick")
  passes=$(grep -c '^passes' "$log.pick" || true)
  count=$((count - passes))
  echo "$passes of them hold an edited item of the runtime and did not run it: they pass as before"
  most=${SMELT_PARITY_SAMPLE:-$count}
  picked=("${picked[@]:0:most}")
  after=("${after[@]:0:most-${#picked[@]}}")
fi
left=$((count - ${#picked[@]} - ${#after[@]}))
mapfile -t picked < <(printf '%s\n' "${picked[@]}" | cat "$log.built" - | sed '/^$/d' | awk '!seen[$0]++')
status=0
check "${picked[@]}" || status=$?
if [ "$status" -eq 0 ] && [ "${#after[@]}" -gt 0 ]; then
  echo "the runtime changed: ${#after[@]} more tests may have run an edited item of it"
  check "${after[@]}" || status=$?
elif [ "${#after[@]}" -gt 0 ]; then
  echo "stopped: ${#after[@]} more tests may have run a runtime item you edited" >&2
fi
keep
[ "$status" -eq 0 ] || exit "$status"
finish "$((left > 0 ? left : 0))"
