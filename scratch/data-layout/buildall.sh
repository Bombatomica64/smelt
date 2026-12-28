#!/usr/bin/env bash
# buildall.sh <variant>...: all variants in one workspace, one queue job.
cd ~/scratch/data-layout; mkdir -p exe
{ echo '[workspace]'; echo 'resolver = "3"'; printf 'members = ['; for n in "$@"; do printf '"v/%s",' $n; done; echo ']'; printf '\n[profile.release]\nlto = "thin"\ncodegen-units = 1\n'; } > Cargo.toml
for n in "$@"; do python3 - v/$n/Cargo.toml $n <<'P'
import sys,re
p,n=sys.argv[1:]; t=open(p).read()
t=re.sub(r'(?m)^\[workspace\]\n','',t); t=re.sub(r'\[profile\.release\]\n(?:[^\[\n].*\n?)*','',t); t=re.sub(r'(?m)^name = .*',f'name = "v-{n}"',t,count=1); open(p,'w').write(t)
P
 rm -f exe/$n; done
CARGO_INCREMENTAL=0 CARGO_TARGET_DIR=~/scratch/data-layout/target ~/scratch/smelt/sem cargo build -q --release --keep-going 2>err-all; grep -B2 -A12 '^error' err-all | head -${ERR:-60}
for n in "$@"; do [ -e target/release/v-$n ] && cp target/release/v-$n exe/$n && echo built $n || echo "FAILED $n"; done
