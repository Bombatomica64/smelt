#!/usr/bin/env bash
# gen.sh <smelt binary> <clones> <program> <out>: generates the benchmark crate of app, es-toolkit, hono or remeda.
# <clones>/<library> is a checkout at the ref of .github/compat/libraries.json, prepared by
# `python3 scripts/ci_corpus.py prepare <library>` (its target/compat-repos). app needs none.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd); smelt=$(realpath "$1"); lib=$3; mkdir -p "$4"; out=$(realpath "$4")
case $lib in
  app) at=$(mktemp -d); cp -r "$here/app/src" "$at/" ;;
  remeda) at=$(realpath "$2/$lib"); cp "$here/$lib/bench.ts" "$at/packages/remeda/src/bench.ts" ;;
  *) at=$(realpath "$2/$lib"); cp "$here/$lib/bench.ts" "$at/src/bench.ts" ;;
esac
sed "s#@OUT@#$out#" "$here/$lib/Smelt-bench.toml" > "$at/Smelt-bench.toml"
"$smelt" --manifest-path "$at/Smelt-bench.toml" build
