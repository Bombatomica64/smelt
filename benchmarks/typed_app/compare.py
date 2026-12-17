"""Build the typed app for four engines, compare every output, then time every stage."""

import argparse
import json
import os
import re
import statistics
import subprocess
from pathlib import Path

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
WORK = ROOT / "target/bench-typed-app"
TOOLS = ROOT / "benchmarks/tools/node_modules/.bin"
SMELT = ROOT / "target/release/smelt"
HALVES = ("remeda", "es-toolkit", "app")
ENGINES = ["smelt", "bun", "node", "hand"]
METRICS = ("cpu_ns_per_op", "ns_per_op_median")
ROUNDS = 5


def stages():
    """`<half>/<stage>` for every case of the stage tables."""
    return [
        f"{half}/{stage}"
        for half in HALVES
        for stage in re.findall(
            r'case "([^"]+)": return JSON', (HERE / f"stages/{half}.ts").read_text()
        )
    ]


def generate(half):
    """Transpile one crate and give it the native driver."""
    manifest = HERE / f"smelt/{half}.Smelt.toml"
    subprocess.run([SMELT, "--manifest-path", manifest, "build"], check=True)
    src = WORK / half / "src"
    (src / "harness.rs").write_text((HERE.parent / "rust/smelt_bench_harness.rs").read_text())
    (src / "driver.rs").write_text((HERE / "driver.rs").read_text())
    main = src / "main.rs"
    # The generated entry point runs the module initializers.
    text, renamed = re.subn(
        r"^fn main\(\)", "fn smelt_generated_main()", main.read_text(), flags=re.M
    )
    if renamed != 1:
        raise RuntimeError(f"{half}: expected one generated entry point")
    main.write_text(
        f"{text}\nmod driver;\nmod harness;\n"
        "fn main() { let _ = smelt_generated_main(); driver::run(); }\n"
    )


def build(cargo):
    for half in HALVES:
        generate(half)
        subprocess.run([*cargo, "build", "--release"], cwd=WORK / half, check=True)
    subprocess.run([*cargo, "build", "--release"], cwd=HERE / "reference", check=True)
    bundle = [TOOLS / "bun", "build", HERE / "driver.mjs", "--outfile"]
    subprocess.run([*bundle, WORK / "node.mjs", "--target=node"], check=True)
    subprocess.run([*bundle, WORK / "standalone", "--compile"], check=True)


def command(engine, stage):
    return {
        "smelt": [WORK / stage.split("/")[0] / "target/release/typed_app"],
        "node": [TOOLS / "node", WORK / "node.mjs"],
        "bun": [WORK / "standalone"],
        "hand": [HERE / "reference/target/release/typed-app-reference"],
    }[engine] + [stage]


def output(engine, stage):
    """A stage's whole result as JSON, or how the engine failed."""
    run = subprocess.run(
        [*command(engine, stage), "show"], capture_output=True, text=True, timeout=120
    )
    return run.stdout if run.returncode == 0 else f"exit {run.returncode}: {run.stderr}"


def verify(names):
    """The stages every engine answers alike. The others are reported and never timed."""
    agreed = []
    for stage in names:
        expected = output("node", stage)
        if not expected.startswith(("{", "[", '"')) and not expected[:1].isdigit():
            raise RuntimeError(f"{stage}: node gave no result: {expected[:500]}")
        wrong = [engine for engine in ENGINES if output(engine, stage) != expected]
        if wrong:
            print(f"WRONG OUTPUT, NOT TIMED: {stage} on {', '.join(wrong)}", flush=True)
        else:
            agreed.append(stage)
    print(f"{len(agreed)} of {len(names)} stages agree on {', '.join(ENGINES)}", flush=True)
    return agreed


def show_table(records):
    for metric in METRICS:
        print(f"\n{metric}, µs per call: median (min–max)")
        print(f"| Stage | {' | '.join(ENGINES)} |")
        for stage in dict.fromkeys(row["stage"] for row in records):
            cells = [f"`{stage}`"]
            for engine in ENGINES:
                times = [
                    row[metric] / 1000
                    for row in records
                    if (row["stage"], row["engine"]) == (stage, engine)
                ]
                cells.append(
                    f"{statistics.median(times):,.1f} ({min(times):,.1f}–{max(times):,.1f})"
                )
            print(f"| {' | '.join(cells)} |")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "out", type=Path, nargs="?", help="new observations file; omit to only compare outputs"
    )
    parser.add_argument("--build", action="store_true", help="transpile and compile first")
    parser.add_argument("--cargo", default="corgi", help="cargo, or a wrapper that caps memory")
    parser.add_argument("--only", default="", help="keep the stages whose name contains this")
    args = parser.parse_args()
    if args.build:
        build(args.cargo.split())
    names = verify([stage for stage in stages() if args.only in stage])
    if not args.out:
        return
    records = []
    with args.out.open("x") as out:
        for i in range(ROUNDS):
            for position, stage in enumerate(names):
                start = (i + position) % len(ENGINES)
                for engine in ENGINES[start:] + ENGINES[:start]:
                    run = subprocess.check_output(command(engine, stage), timeout=120)
                    result = json.loads(run)
                    row = {"round": i, "stage": stage, "engine": engine}
                    row |= {key: result[key] for key in (*METRICS, "iterations", "samples")}
                    row["load"] = round(os.getloadavg()[0], 1)
                    records.append(row)
                    print(json.dumps(row), file=out, flush=True)
            print(f"round {i} done", flush=True)
    show_table(records)


if __name__ == "__main__":
    main()
