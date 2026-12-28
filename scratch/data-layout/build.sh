#!/usr/bin/env bash
# build.sh <variant>...: release build of v/<variant> into exe/<variant>; own package name per variant.
cd ~/scratch/data-layout; mkdir -p exe
for n in "$@"; do d=v/$n
 sed -i "0,/^name = .*/s//name = \"v-$n\"/" $d/Cargo.toml; grep -q '^\[workspace\]' $d/Cargo.toml || printf '\n[workspace]\n' >> $d/Cargo.toml
 grep -q 'profile.release' $d/Cargo.toml || printf '\n[profile.release]\nlto = "thin"\ncodegen-units = 1\n' >> $d/Cargo.toml
 touch $d/src/main.rs; rm -f exe/$n
 CARGO_INCREMENTAL=0 CARGO_TARGET_DIR=~/scratch/data-layout/target CARGO_PROFILE_RELEASE_DEBUG=${DBG:-false} ~/scratch/smelt/sem cargo build -q --release --manifest-path $d/Cargo.toml 2>err-$n || { grep -A12 '^error' err-$n | head -${ERR:-60}; echo "FAILED $n"; continue; }
 mv target/release/v-$n exe/$n && rm -f err-$n && echo built $n; done
