"""Scratch: every program of `programs/` against Node, as one crate with one binary each."""
import concurrent.futures as cf, hashlib, json, os, pathlib, shutil, subprocess, sys

smelt, programs, work, report = (pathlib.Path(a).resolve() for a in sys.argv[1:5])
crate = work / "crate"
(crate / "src/bin").mkdir(parents=True)
(work / "node").mkdir()
(work / "node/package.json").write_text('{"type":"module"}')
names = sorted(p.stem for p in programs.glob("*.ts"))


def run(cmd, cwd=None):
    try:
        r = subprocess.run([str(c) for c in cmd], cwd=cwd, capture_output=True, text=True, timeout=120)
        return r.returncode, r.stdout, r.stderr
    except subprocess.TimeoutExpired:
        return "timeout", "", ""


def transpile(n):
    d = work / "t" / n
    (d / "src").mkdir(parents=True)
    shutil.copy(programs / f"{n}.ts", d / "src/main.ts")
    shutil.copy(programs / f"{n}.ts", work / "node" / f"{n}.ts")
    (d / "Smelt.toml").write_text(
        f'[project]\nname = "{n}"\nversion = "0.1.0"\n\n[sources]\nentries = ["src/main.ts"]\n\n'
        f'[output]\ntarget = "./dist"\ncrate-name = "{n}"\nbuild = false\n')
    code, _, err = run([smelt, "build"], d)
    node = run(["node", "--experimental-transform-types", "--no-warnings", f"{n}.ts"], work / "node")
    out = {"node": [node[0], node[1]]}
    if code != 0:
        return n, out | {"result": "REFUSED", "why": err[-600:]}, []
    shutil.copytree(d / "dist/src", crate / "src/bin" / n)
    text = b"".join(p.read_bytes() for p in sorted((d / "dist/src").rglob("*.rs")))
    toml = (d / "dist/Cargo.toml").read_text()
    deps = [l for l in toml.split("[dependencies]")[1].split("\n[")[0].splitlines() if l.strip()]
    return n, out | {"sha": hashlib.sha256(text).hexdigest()}, deps


with cf.ThreadPoolExecutor(os.cpu_count()) as pool:
    done = list(pool.map(transpile, names))
results = {n: r for n, r, _ in done}
deps = sorted({l for *_, ds in done for l in ds})
(crate / "Cargo.toml").write_text(
    '[package]\nname = "programs"\nversion = "0.1.0"\nedition = "2024"\n\n[dependencies]\n' + "\n".join(deps)
    + "\n\n[profile.dev]\ndebug = 0\nincremental = false\n")
log = open(work / "cargo.txt", "w")
subprocess.run(["cargo", "build", "--bins", "--keep-going", "--message-format", "short"], cwd=crate, stderr=log,
               env=os.environ | {"RUSTFLAGS": "-Awarnings"})
for n, r in results.items():
    if "result" in r:
        continue
    exe = crate / "target/debug" / n
    if not exe.exists():
        r["result"] = "NOBUILD"
        continue
    code, out, err = run([exe])
    r["got"] = [code, out, err[-600:]]
    same = out == r["node"][1] and (code == 0) == (r["node"][0] == 0)
    r["result"] = "SAME" if same else "DIFF"
report.write_text(json.dumps(results, indent=1))
count = {}
for r in results.values():
    count[r["result"]] = count.get(r["result"], 0) + 1
print(count)
for n, r in results.items():
    if r["result"] in ("DIFF", "NOBUILD"):
        print(r["result"], n)
