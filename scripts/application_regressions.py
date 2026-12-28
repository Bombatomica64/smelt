"""Run strict application probes and the Changesets behavior control. See .github/compat/applications."""
import argparse
from collections import Counter
import json
from pathlib import Path
import re
import shutil
import subprocess
import tempfile

ROOT = Path(__file__).resolve().parents[1]
FIXTURES = ROOT / ".github/compat/applications"
TARGETS = json.loads((FIXTURES / "targets.json").read_text())


def manifest(directory, root, entry):
    if not (directory / entry).is_file():
        raise FileNotFoundError(entry)
    (directory / "Smelt.toml").write_text(f"""[project]
name = "application"
version = "0.1.0"
[sources]
roots = ["{root}"]
entries = ["{entry}"]
test-globs = []
[output]
target = "./generated"
crate-name = "application"
build = false
[rust]
edition = "2024"
[strict]
typescript = true
python = true
""")


def measure(report, diagnostics):
    if report["files_scanned"] < 1:
        raise ValueError("No sources scanned")
    if report.get("abort_file", "").startswith("("):
        raise ValueError(report["abort_file"])
    if report["transpiled"]:
        return {"compiled": True}
    checker = Counter(re.findall(r"^error\[type-check\]: .*?:\d+:\d+: ([\w-]+):", diagnostics, re.M))
    if diagnostics.count("error[type-check]:") != checker.total():
        raise ValueError(f"Unrecognized type checker failure: {diagnostics}")
    blockers = Counter()
    for item in report["blockers"]:
        blockers[item["category"] + ": " + item["shape"]] += item["occurrences"]
    if not checker and not (blockers and report.get("abort_file")):
        raise ValueError(f"No measured blockers: {diagnostics}")
    return {"checker": dict(checker), "lowering": dict(blockers)}


def probe(smelt, directory, root, entry):
    manifest(directory, root, entry)
    report = directory / "probe.json"
    report.unlink(missing_ok=True)
    result = subprocess.run([smelt, "probe", "--format", "json", "--output", report],
                            cwd=directory, text=True, stderr=subprocess.PIPE)
    if result.stderr:
        print(result.stderr, flush=True)
    result.check_returncode()
    document = json.loads(report.read_text())
    measurement = measure(document, result.stderr)
    if document["transpiled"]:
        subprocess.run(["cargo", "build"], cwd=directory / "generated", check=True)
    return measurement


def prepare(name, target, directory, dashboard):
    def run(*cmd):
        subprocess.run(cmd, check=True, cwd=directory)

    if name == "smelt":
        shutil.copytree(ROOT / "scripts", directory / "scripts", ignore=shutil.ignore_patterns("__pycache__"))
        return
    if name == "dashboard":
        # Only tracked files at the pin. Never copy a deployment's configuration.
        archive = subprocess.check_output(["git", "archive", target["ref"], target["root"]], cwd=dashboard)
        subprocess.run(["tar", "-x"], input=archive, cwd=directory, check=True)
        return
    run("git", "init", "-q")
    run("git", "fetch", "--depth=1", f"https://github.com/{target['repo']}.git", target["ref"])
    run("git", "checkout", "--detach", target["ref"])
    if name == "labeler":
        run("npm", "ci", "--ignore-scripts", "--no-audit", "--no-fund")
        run("node_modules/.bin/tsc", "--noEmit")
    else:
        # Changesets also spawns pnpm during packaging. Keep the pinned binary
        # on PATH for the build and its children, even on a clean runner.
        manager = json.loads((directory / "package.json").read_text())["packageManager"]
        pnpm = ("npm", "exec", "--yes", "--package=" + manager, "--", "pnpm")
        run(*pnpm, "install", "--frozen-lockfile", "--ignore-scripts")
        run(*pnpm, "run", "build:routes" if name == "rsshub" else "build")


def changesets_control(smelt, directory):
    entry = "packages/should-skip-package/src/probe.ts"
    shutil.copyfile(FIXTURES / "skip.ts", directory / entry)
    manifest(directory, "packages", entry)
    expected = b"false\ntrue\ntrue\nfalse\ntrue\n"
    if subprocess.check_output(["node", entry], cwd=directory) != expected:
        raise ValueError("Upstream package selection disagrees with the five expected answers")
    subprocess.run([smelt, "build"], cwd=directory, check=True)
    crate = directory / "generated"
    counts = json.loads((crate / "smelt-typedness.json").read_text())["total"]
    print("Package selection:", counts)
    for kind in ("values", "reads", "calls"):
        if counts[kind]["erased"] or not counts[kind]["concrete"]:
            raise ValueError(f"Lost typed {kind} in package selection")
    if subprocess.check_output(["cargo", "run", "--quiet"], cwd=crate) != expected:
        raise ValueError("Generated Rust disagrees with the five expected answers")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("name", choices=TARGETS)
    parser.add_argument("--dashboard", type=Path, help="Local Git checkout for the private dashboard")
    parser.add_argument("--smelt", type=Path, default=ROOT / "target/debug/smelt")
    args = parser.parse_args()
    if args.name == "dashboard" and not args.dashboard:
        parser.error("dashboard requires --dashboard PATH")
    target = TARGETS[args.name]
    smelt = args.smelt.resolve(strict=True)
    baseline = json.loads((FIXTURES / "baseline.json").read_text())[args.name]
    if set(baseline) != set(target["entries"]) or not baseline:
        raise ValueError("Baseline must cover exactly the configured entries")
    changed = []
    with tempfile.TemporaryDirectory() as work:
        directory = Path(work)
        prepare(args.name, target, directory, args.dashboard)
        for entry in target["entries"]:
            print("Probing", entry, flush=True)
            actual = probe(smelt, directory, target["root"], entry)
            print(json.dumps(actual, indent=2, ensure_ascii=False))
            if actual != baseline[entry]:
                changed.append(entry)
                print("Expected", json.dumps(baseline[entry], indent=2, ensure_ascii=False))
        if args.name == "changesets":
            changesets_control(smelt, directory)
    if changed:
        raise SystemExit(f"Review changed application results for {changed}. Pin verified improvements.")


if __name__ == "__main__":
    main()
