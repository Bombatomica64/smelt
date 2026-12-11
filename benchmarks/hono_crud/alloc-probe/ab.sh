#!/usr/bin/env bash
# Interleaved A/B: per round, per variant, fresh server + /dev/shm db, 20 seeded rows, sequential single
# connection. Per scenario: warm-up pass, then `perf stat -e instructions:u,cycles:u,task-clock` over exactly
# the N measured requests. Row: round variant scenario instr_per_req cycles_per_req cpu_us_per_req; then one
# `rss` row per server: peak RSS (KiB) and the server's /__probe/report.
# results/region/ab-instr-taskclock.tsv predates the cycles column (instr, cpu_us);
# ab-instr-cycles.tsv has (instr, cycles).
set -euo pipefail
rounds=$1 n=$2; shift 2
port=3990
for r in $(seq "$rounds"); do
  for spec in "$@"; do
    v=${spec%%=*} bin=${spec#*=}
    wd=$(mktemp -d /dev/shm/region-ab.XXXX); cd "$wd"
    PORT=$port "$bin" >server.log 2>&1 & pid=$!
    for _ in $(seq 100); do curl -s -o /dev/null "http://127.0.0.1:$port/nope" && break; sleep 0.1; done
    base=http://127.0.0.1:$port
    for i in $(seq 20); do curl -s -o /dev/null -X POST -H 'content-type: application/json' -d "{\"title\":\"seed $i\"}" "$base/todos"; done
    for s in list get badid nope update delete create; do
      for ((k=0;k<n;k++)); do
        case $s in
          list) echo "url = \"$base/todos\"";; get) echo "url = \"$base/todos/1\"";;
          badid) echo "url = \"$base/todos/abc\"";; nope) echo "url = \"$base/nope\"";;
          update) printf 'url = "%s/todos/1"\nrequest = "PATCH"\nheader = "content-type: application/json"\ndata = "{\\"done\\":true}"\n' "$base";;
          create) printf 'url = "%s/todos"\nrequest = "POST"\nheader = "content-type: application/json"\ndata = "{\\"title\\":\\"bench\\"}"\n' "$base";;
          delete) printf 'url = "%s/todos/%d"\nrequest = "DELETE"\n' "$base" $((1000000 + k));;
        esac
        echo 'output = "/dev/null"'; ((k+1<n)) && echo next || true
      done > c.cfg
      curl -s -K c.cfg >/dev/null
      sudo perf stat -x, -e instructions:u,cycles:u,task-clock -p $pid -o ps.txt -- curl -s -K c.cfg >/dev/null
      ins=$(awk -F, '/instructions/{print $1}' ps.txt); cyc=$(awk -F, '/cycles/{print $1}' ps.txt); tc=$(awk -F, '/task-clock/{print $1}' ps.txt)
      echo -e "$r\t$v\t$s\t$(awk -v a=$ins -v n=$n 'BEGIN{printf "%.0f",a/n}')\t$(awk -v a=$cyc -v n=$n 'BEGIN{printf "%.0f",a/n}')\t$(awk -v a=$tc -v n=$n 'BEGIN{printf "%.1f",a*1000/n}')"
    done
    echo -e "$r\t$v\trss\t$(awk '/VmHWM/{print $2}' /proc/$pid/status)\t$(curl -s $base/__probe/report | head -c 300 | tr '\n' ' ')"
    kill $pid; sleep 0.2; cd /; rm -rf "$wd"
  done
done
