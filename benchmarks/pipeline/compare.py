"""Time a TS record pipeline through two compilers and both JS engines."""

import argparse
import csv
import json
from pathlib import Path
import shutil
import subprocess
import sys

HERE = Path(__file__).resolve().parent
BENCH = HERE.parent
WORK = BENCH.parent / "target/bench-pipeline"
TOOLS = BENCH / "tools/node_modules/.bin"


def build(compiler, label):
    project = WORK / label
    project.mkdir(parents=True, exist_ok=True)
    for name in ("main.ts", "Smelt.toml"):
        shutil.copy(HERE / name, project)
    subprocess.run([compiler.resolve(), "build"], cwd=project, check=True, stdout=sys.stderr)
    dist = project / "dist"
    # Separate corgi's cached workspace roots for otherwise identical manifests.
    with (dist / "Cargo.toml").open("a") as manifest:
        manifest.write(f"\n# pipeline {label}\n")
    src = dist / "src"
    shutil.copy(BENCH / "rust/smelt_bench_harness.rs", src / "harness.rs")
    shutil.copy(HERE / "driver.rs", src)
    main = src / "main.rs"
    text = main.read_text()
    if text.count("fn main() {") != 1:
        raise RuntimeError("expected one generated entry point")
    main.write_text(text.replace("fn main() {", "mod driver;\nmod harness;\nfn main() { driver::run();"))
    subprocess.run(["corgi", "build", "--release"], cwd=dist, check=True, stdout=sys.stderr)
    return [dist / "target/release/record_pipeline"]


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("before", type=Path)
    parser.add_argument("after", type=Path)
    args = parser.parse_args()
    commands = [(name, build(path, name)) for name, path in vars(args).items()]
    driver = HERE / "driver.mjs"
    bun = WORK / "standalone"
    subprocess.run([TOOLS / "bun", "build", "--compile", driver, "--outfile", bun],
                   check=True, stdout=sys.stderr)
    commands.extend([("bun", [bun]), ("node", [TOOLS / "node", "--experimental-strip-types", driver])])
    writer = csv.writer(sys.stdout, lineterminator="\n")
    fields = ["checksum", "cpu_ns_per_op", "ns_per_op_median", "iterations", "samples"]
    writer.writerow(["round", "engine", *fields])
    for i in range(5):
        start = i % len(commands)
        for engine, command in commands[start:] + commands[:start]:
            result = json.loads(subprocess.check_output(command))
            if result["checksum"] != 3475094833 or not result["cpu_ns_per_op"]:
                raise RuntimeError(f"{engine} returned invalid measurement {result}")
            writer.writerow([i, engine, *(result[field] for field in fields)])
            sys.stdout.flush()


if __name__ == "__main__":
    main()
