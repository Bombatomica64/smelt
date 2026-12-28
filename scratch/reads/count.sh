#!/usr/bin/env bash
# count.sh <program>: builds every variant scratch/reads/<program>-*, checks that it prints what <program>-b0
# prints, and counts its instructions. A `runs` variant prints how often each of its copies ran.
set -uo pipefail
cd "$(dirname "$0")"; export CARGO_INCREMENTAL=0 CARGO_TARGET_DIR=$HOME/t CARGO_PROFILE_RELEASE_STRIP=none CARGO_PROFILE_RELEASE_DEBUG=${DBG:-false}
mkdir -p ~/x; bad=0
for d in $1-b0 $(ls -d $1-* | grep -v "^$1-b0$"); do
  # A name of its own for each variant, so that cargo never takes one for another.
  sed -i "s/^name = .*/name = \"v-$d\"/" $d/Cargo.toml
  if ! cargo +1.100.1 build -q --release --manifest-path $d/Cargo.toml 2>err; then grep -A9 '^error' err | head -60; echo "FAILED $d"; bad=1; continue; fi
  mv ~/t/release/v-$d ~/x/$d; ~/x/$d >~/x/$d.txt 2>~/x/$d.err
  echo "RUNS $d prints $(head -c 60 ~/x/$d.txt)"
  cmp ~/x/$1-b0.txt ~/x/$d.txt || { echo "OTHER OUTPUT $d"; bad=1; }
  case $d in
    *-runs) paste -d' ' <(grep ^SITE ~/x/$d.err | cut -d' ' -f3) $d/names | sort -rn | awk '$1>=1000' | cut -c1-260 | sed 's/^/RUNS /' ;;
    *) n=$(valgrind --tool=cachegrind --cache-sim=no --cachegrind-out-file=$HOME/x/$d.cg ~/x/$d 2>&1 >/dev/null | grep 'I *refs' | tr -d ', ' | sed 's/.*://')
       [ $d = $1-b0 ] && base=$n; echo "RESULT $d $n $(python3 -c "print(f'{($n/$base-1)*100:+.3f}%')")"
       [ $d = $1-b0 ] || cg_annotate --diff --no-annotate --threshold=0.02 --mod-funcname='s/\bv_[a-z_]+?_(b0|shared|free|both|one|field|element|order|uniq)::/::/g' ~/x/$1-b0.cg ~/x/$d.cg 2>&1 | grep -aE '^ *-?[0-9,]+ \(' | cut -c1-230 | head -${TOP:-14} | sed "s/^/DIFF $d /" ;;
  esac
done
exit $bad
