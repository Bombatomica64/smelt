#!/bin/bash
# runs inside one slot: the crates given, plus those waiting in b/extra when the slot is got
cd ~/scratch/ownership-ceiling/b; export CARGO_INCREMENTAL=0; 
X=extra; touch $X; mapfile -t E < $X; : > $X; L=("$@" "${E[@]}")
a=(); for c in "${L[@]}"; do [ -n "$c" ] && { a+=(-p "$c"); rm -f ../x/$c target/release/$c; }; done
cargo +stable build -q --release --keep-going "${a[@]}" 2>err-$1
grep -E '^error' -A9 err-$1 | head -${LINES_MAX:-90}
for c in "${L[@]}"; do [ -n "$c" ] && { [ -f target/release/$c ] && cp target/release/$c ../x/ && echo "built $c" || echo "FAILED $c"; }; done
