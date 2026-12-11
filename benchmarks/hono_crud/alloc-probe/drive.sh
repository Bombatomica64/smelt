#!/usr/bin/env bash
# Sequential single-connection request driver for the allocation probe (NOT a throughput benchmark).
# Usage: drive.sh <server-binary> <port> <n-per-scenario>
set -euo pipefail
bin=$1 port=$2 n=${3:-2000}
wd=$(mktemp -d /dev/shm/region-probe.XXXX)
trap 'kill $pid 2>/dev/null || true; rm -rf "$wd"' EXIT
cd "$wd"
PORT=$port "$bin" >server.log 2>&1 &
pid=$!
for _ in $(seq 100); do curl -s -o /dev/null "http://127.0.0.1:$port/nope" && break; sleep 0.1; done
base=http://127.0.0.1:$port
for i in $(seq 20); do curl -s -o /dev/null -X POST -H 'content-type: application/json' -d "{\"title\":\"seed $i\"}" "$base/todos"; done

cfg() { # name -> curl config with n requests
  local name=$1 k
  for ((k = 0; k < n; k++)); do
    case $name in
      list) echo "url = \"$base/todos\"";;
      get) echo "url = \"$base/todos/1\"";;
      badid) echo "url = \"$base/todos/abc\"";;
      nope) echo "url = \"$base/nope\"";;
      update) printf 'url = "%s/todos/1"\nrequest = "PATCH"\nheader = "content-type: application/json"\ndata = "{\\"done\\":true}"\n' "$base";;
      create) printf 'url = "%s/todos"\nrequest = "POST"\nheader = "content-type: application/json"\ndata = "{\\"title\\":\\"bench\\"}"\n' "$base";;
      delete) printf 'url = "%s/todos/%d"\nrequest = "DELETE"\n' "$base" $((1000000 + k));;
    esac
    echo 'output = "/dev/null"'
    ((k + 1 < n)) && echo next || true
  done
}
for s in list get badid nope update delete create; do
  cfg "$s" > "$s.cfg"
  curl -s -K "$s.cfg" >/dev/null               # warm-up pass (same count)
  curl -s -o /dev/null "$base/__probe/reset"
  t0=$(awk '{print $14+$15}' /proc/$pid/stat)
  curl -s -K "$s.cfg" >/dev/null
  t1=$(awk '{print $14+$15}' /proc/$pid/stat)
  echo "== $s  server-cpu-us/req=$(awk -v a=$t0 -v b=$t1 -v n=$n -v t=$(getconf CLK_TCK) 'BEGIN{printf "%.1f",(b-a)/t*1e6/n}')"
  curl -s "$base/__probe/report"
done
echo "== rss $(grep -E 'VmHWM|VmRSS' /proc/$pid/status | tr -s ' \n' ' ')"
