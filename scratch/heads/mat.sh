#!/usr/bin/env bash
# mat.sh <name=binary>...: does each program generate with each binary
cd "$(dirname "$0")"
for spec in "$@"; do n=${spec%%=*}; b=${spec#*=}; for p in ${PROGS:-sk0 sk1 sk2 sk3 sk4 sk5 sk6 sk7}; do
 d=out/$n/$p; mkdir -p $d/src; cp programs/$p.ts $d/src/main.ts
 printf '[project]\nname = "e"\nversion = "0.1.0"\n\n[sources]\nentries = ["src/main.ts"]\n\n[output]\ntarget = "./dist"\ncrate-name = "e2e"\nbuild = false\n' > $d/Smelt.toml
 if timeout 60 $b --manifest-path $d/Smelt.toml build > $d/out.txt 2>&1; then r=ok; else r="FAIL($(grep -o 'no definition: .*' $d/out.txt | cut -c16-40))"; fi; printf '%s %s %s\n' $n $p "$r"; done; done
# 1798402296
