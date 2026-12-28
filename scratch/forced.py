"""forced.py <smelt> <tree> <shard> <shards>: takes every copy rustc does not ask for out of the parity programs
of one file, runs them, and names the copies without which a program prints something else."""
import concurrent.futures, contextlib, io, json, os, re, shutil, subprocess, sys
from pathlib import Path

smelt, tree, shard, shards = Path(sys.argv[1]).resolve(), Path(sys.argv[2]).resolve(), int(sys.argv[3]), int(sys.argv[4])
sys.path.insert(0, str(tree / "scripts"))
import force_copies as fc
FIX = tree / "crates/smelt-transpiler/tests/fixtures/node-parity"
WORK = Path.home() / "forced"
CHECK = "cargo check --message-format=json"
MANIFEST = '[project]\nname = "node-parity"\nversion = "0.1.0"\n\n[sources]\nentries = ["src/main.ts"]\n\n[output]\ntarget = "./dist"\ncrate-name = "node_parity"\nbuild = false\n'

def env(slot):
    return {**os.environ, "CARGO_TARGET_DIR": str(WORK / f"t{slot}"), "CARGO_PROFILE_DEV_DEBUG": "0", "TZ": os.environ["PARITY_TZ"], "RUSTFLAGS": "-Awarnings", "CARGO_BUILD_JOBS": "1", "CARGO_INCREMENTAL": "0"}

def errors(command, crate, slot):
    run = subprocess.run(command.split(), cwd=crate, capture_output=True, text=True, env=env(slot))
    found = [m for line in run.stdout.splitlines() if line.startswith("{") and (m := json.loads(line).get("message")) and m.get("level") == "error"]
    if run.returncode and not found: raise RuntimeError(run.stderr[-500:])
    return [m for m in found if m.get("spans")]

def output(crate, slot):
    b = subprocess.run(["cargo", "build", "-q"], cwd=crate, capture_output=True, text=True, env=env(slot))
    if b.returncode: return "BUILD " + b.stderr[:1500]
    try: r = subprocess.run([str(WORK / f"t{slot}/debug/node_parity")], capture_output=True, text=True, env=env(slot), timeout=30, cwd=crate)
    except subprocess.TimeoutExpired: return "TIMEOUT"
    return r.stdout + (f"\nEXIT {r.returncode} {r.stderr[-400:]}" if r.returncode else "")

def where(copies, site):
    name, at = copies.sites[site]; text = copies.texts[name]
    inside = re.findall(rb"\bfn (\w+)", text[:at])
    return {"fn": inside[-1].decode() if inside else "", "file": name, "line": text.count(b"\n", 0, at) + 1, "before": text[max(0, at - 90):at].decode(errors="replace").splitlines()[-1], "after": text[at:at+60].decode(errors="replace").splitlines()[0]}

def one(name, slot):
    top = WORK / f"w{slot}"; shutil.rmtree(top, ignore_errors=True); (top / "src").mkdir(parents=True)
    shutil.copy(FIX / f"{name}.ts", top / "src/main.ts"); (top / "Smelt.toml").write_text(MANIFEST)
    g = subprocess.run([str(smelt), "build"], cwd=top, capture_output=True, text=True)
    if g.returncode: return {"name": name, "skip": "generate " + g.stderr[-200:]}
    table = json.loads(subprocess.run([str(smelt), "sharing-report", "Smelt.toml"], cwd=top, capture_output=True, text=True).stdout or "{}")
    kept = [{"fn": k["body"], "of": k["variable"], "why": k["witness"]["obstacle"], "does": k["does"][:160], "meets": k["meets"][:160], "runs": k["runs"]} for t in table.get("tried", [])[:1] for k in t["kept"]]
    crate = top / "dist"; want = (FIX / f"{name}.stdout").read_text()
    before = output(crate, slot)
    if before != want: return {"name": name, "skip": "differs as it is: " + before[-200:]}
    copies = fc.Copies(crate, lambda t, a: True); total = len(copies.sites); rounds = 0
    while True:
        places = copies.write(crate); found = errors(CHECK, crate, slot)
        if not found: break
        rounds += 1; back = set()
        for m in found: back |= fc.blamed(m, places, lambda n: (crate / n).read_bytes())
        if not back: return {"name": name, "skip": "unexplained " + found[0].get("rendered", "")[:400]}
        copies.out -= back
    left = sorted(copies.out); culprits = []
    asked = [[w["fn"], w["before"][-60:], w["after"][:24]] for w in (where(copies, s) for s in range(len(copies.sites)) if s not in copies.out)]
    def same(out):
        copies.out = set(out); copies.write(crate); return output(crate, slot) == want
    good = list(left)
    while good and not same(good):
        if len(culprits) >= 12: return {"name": name, "skip": "more than 12 copies change what it prints", "culprits": culprits}
        low, high = 0, len(good)
        while high - low > 1:
            mid = (low + high) // 2
            if same(good[:mid]): low = mid
            else: high = mid
        c = good.pop(high - 1); culprits.append(where(copies, c))
    return {"name": name, "copies": total, "left": [where(copies, s) for s in good], "culprits": culprits, "rounds": rounds, "kept": kept, "asked": asked}

names = sorted(p.stem for p in FIX.glob("*.stdout") if (FIX / f"{p.stem}.ts").exists() and not (FIX / p.stem).is_dir() and not p.stem.endswith(".node"))
names = [n for i, n in enumerate(names) if i % shards == shard]
WORK.mkdir(exist_ok=True); results = []
def worker(slot):
    for n in names[slot::4]:
        try: r = one(n, slot)
        except BaseException as e: r = {"name": n, "skip": f"{type(e).__name__} {e}"[:400]}
        results.append(r); print(json.dumps({**r, "left": len(r.get("left", [])), "kept": len(r.get("kept", []))})[:700], flush=True)
with concurrent.futures.ThreadPoolExecutor(4) as pool: list(pool.map(worker, range(4)))
Path("forced.json").write_text(json.dumps(results))
done = [r for r in results if "skip" not in r]
print("PROGRAMS", len(done), "skipped", len(results) - len(done), "copies", sum(r["copies"] for r in done), "left", sum(len(r["left"]) for r in done), "culprits", sum(len(r["culprits"]) for r in done))
