#!/usr/bin/env bash
# Regenerate `expected.hir` and `expected.mir` for the TypeScript and
# Python end-to-end examples.
#
# The companion to `regen-example-rust.sh`. Both dumps print the module's whole
# TYPE TABLE, so any change to the order in which types are interned renumbers
# or reorders it across every example that reaches the changed path — a
# semantically empty diff that still has to land in the goldens. The
# cross-language test stops at the FIRST mismatch, so regenerating one example
# per run turns a table-wide shift into one test cycle per affected example;
# this does them all in one pass.
#
# Usage:
#   scripts/regen-example-dumps.sh <smelt-binary> [example ...]
#
# With no example names, every directory under examples/*/end-to-end that has an
# `expected.hir` is regenerated. Only files whose bytes actually change are
# written, so unaffected goldens keep their mtimes.
set -euo pipefail

smelt=$1
shift

names=("$@")

tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT

for dir in examples/*/end-to-end/*/; do
  dir=${dir%/}
  name=$(basename "$dir")
  if [ "${#names[@]}" -gt 0 ] && [[ " ${names[*]} " != *" $name "* ]]; then
    continue
  fi
  [ -f "$dir/expected.hir" ] || continue
  input=$(ls "$dir"/input.{ts,py} 2>/dev/null || true)
  [ -n "$input" ] || { echo "skip $name (no input)"; continue; }
  for kind in hir mir; do
    "$smelt" "dump-$kind" "$input" >"$tmp/out"
    if cmp -s "$tmp/out" "$dir/expected.$kind"; then
      continue
    fi
    cp "$tmp/out" "$dir/expected.$kind"
    echo "updated $dir/expected.$kind"
  done
done
