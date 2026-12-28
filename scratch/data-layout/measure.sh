#!/usr/bin/env bash
# measure.sh <variant>...: instructions, D1 and LL misses, blocks allocated, peak heap.
cd ~/scratch/data-layout
V=$HOME/scratch/container-reads/vg; export VALGRIND_LIB=$V/usr/libexec/valgrind
printf '%-22s %14s %12s %12s %10s %12s %12s\n' variant instr D1miss LLmiss blocks bytes peak
for n in "$@"; do
 c=$($V/usr/bin/valgrind --tool=cachegrind --cache-sim=yes --D1=32768,8,64 --LL=16777216,16,64 --cachegrind-out-file=/dev/null exe/$n 2>&1 >out-$n)
 g(){ echo "$c" | grep "$1" | sed 's/.*: *//; s/ .*//; s/,//g'; }
 h=$($V/usr/bin/valgrind --tool=dhat --dhat-out-file=/dev/null exe/$n 2>&1 >/dev/null)
 t=$(echo "$h" | grep 'Total:' | sed 's/,//g; s/.*Total: *//'); p=$(echo "$h" | grep 't-gmax:' | sed 's/,//g; s/.*gmax: *//')
 set -- $t; printf '%-22s %14s %12s %12s %10s %12s %12s\n' $n "$(g 'I *refs')" "$(g 'D1 *misses')" "$(g 'LLd misses')" $4 $1 ${p%% *}
done
