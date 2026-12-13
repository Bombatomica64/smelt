"""Verify every notice and aggregate before comparing the four replay engines."""

import argparse
import json
import os
import statistics
import subprocess
from pathlib import Path

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
APP = ROOT / "examples/typescript/order_events"
WORK = ROOT / "target/bench-orders"
TOOLS = ROOT / "benchmarks/tools/node_modules/.bin"
ENGINES = {
    "node": [TOOLS / "node", "--experimental-strip-types", HERE / "driver.ts"],
    "bun": [WORK / "standalone"],
    "smelt": [WORK / "dist-smelt/target/release/bench_orders"],
    "hand": [HERE / "reference/target/release/orders-reference"],
}


def workload(*, sparse=False):
    events = []
    notices = []
    paid = 0

    def send(kind, order, **fields):
        events.append(
            {"kind": kind, "eventId": len(events) + 1, "orderId": order, **fields}
        )

    # Place orders together, then interleave successful and rejected attempts.
    for i in range(1, 321):
        send("placed", i, customer=f"user-{i % 71}", cents=1000 + i)
    for i in range(1, 321):
        if i % 10 == 4:
            send("paid", i + 1000, cents=1000 + i)  # missing order
        if i % 5 == 0:
            send("cancelled", i)
            if i % 10 == 5:
                send("cancelled", i)  # new event, invalid transition
            continue
        if i % 10 == 3:
            send("paid", i, cents=1)  # corrected by the next event
        send("paid", i, cents=1000 + i)
        paid += 1000 + i
    for i in range(1, 321):
        if i % 5 in (2, 3, 4):
            send("shipped", i, tracking=f"PKG-{i}")
            notices.append(
                {"customer": f"user-{i % 71}", "orderId": i, "tracking": f"PKG-{i}"}
            )
            if i % 10 == 2:
                events.append(events[-1])  # redelivery with identical ID

    if sparse:
        # Redeliveries share a dictionary with the first delivery. Remap
        # each entry into a fresh record so shared IDs stay identical.
        for index, event in enumerate(events):
            row = dict(event)
            row["eventId"] *= 7919
            row["orderId"] *= 97
            if index % 3 == 0:
                row = dict(reversed(list(row.items())), metadata={"locale": "us"})
            events[index] = row
        for notice in notices:
            notice["orderId"] *= 97

    report = {
        "orders": 320,
        "paidCents": paid,
        "shipped": 192,
        "cancelled": 64,
        "duplicates": 32,
        "rejected": 96,
    }
    return events, {"report": report, "notices": notices}


def compact(value):
    return json.dumps(value, separators=(",", ":"))


def run(cmd, env):
    return [
        json.loads(line)
        for line in subprocess.check_output(
            cmd, env=env, text=True, timeout=90
        ).splitlines()
    ]


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("out", type=Path)
    parser.add_argument(
        "--before", type=Path, help="previous generated benchmark executable"
    )
    parser.add_argument(
        "--sparse", action="store_true", help="space IDs and vary record shapes"
    )
    args = parser.parse_args()
    engines = dict(ENGINES)
    if args.before:
        engines["before"] = [args.before.resolve()]
    events, expected = workload(sparse=args.sparse)
    env = dict(os.environ, ORDER_EVENTS=compact(events))
    for app in [
        [TOOLS / "node", "--experimental-strip-types", APP / "src/main.ts"],
        [APP / "dist-smelt/target/release/order_events"],
    ]:
        if run(app, env) != [*expected["notices"], expected["report"]]:
            raise ValueError(f"{app} returned the wrong shipment stream")
    report = expected["report"]
    checks = {
        "replay": report["paidCents"] + report["rejected"] + len(expected["notices"]),
        "json": len(compact(expected)),
    }
    names = list(engines)
    with args.out.open("x") as output:
        for i in range(5):
            for mode, check in checks.items():
                env["MODE"] = mode
                start = (i + int(mode == "json")) % len(names)
                for name in names[start:] + names[:start]:
                    result, warm, sample = run(engines[name], env)
                    if result != expected:
                        raise ValueError(f"{name} returned different totals or notices")
                    for measurement, duration in [(warm, 300), (sample, 1200)]:
                        if (
                            measurement["iterations"] < 1
                            or measurement["elapsed"] < duration
                            or measurement["checksum"]
                            != measurement["iterations"] * check
                        ):
                            raise ValueError((name, mode, check, measurement))
                    row = {"round": i, "engine": name, "mode": mode, **sample}
                    print(compact(row), file=output, flush=True)
                    print(i, mode, name, sample["iterations"], flush=True)
    records = list(map(json.loads, args.out.read_text().splitlines()))
    for mode in checks:
        for name in names:
            times = [
                r["elapsed"] * 1000 / r["iterations"]
                for r in records
                if r["engine"] == name and r["mode"] == mode
            ]
            print(
                f"{mode} {name} µs/batch {statistics.median(times):.1f} ({min(times):.1f}–{max(times):.1f})"
            )


if __name__ == "__main__":
    main()
