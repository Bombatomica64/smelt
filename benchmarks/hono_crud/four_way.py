"""Measure four single-core HTTP servers on fresh file-backed SQLite stores."""

import argparse
import http.client
import json
import os
import re
import shlex
import socket
import sqlite3
import subprocess
import tempfile
import time
from contextlib import closing, contextmanager
from pathlib import Path

HERE = Path(__file__).resolve().parent
WORK = HERE.parents[1] / "target"
APP = WORK / "app-check"
SERVERS = {
    "node": ["node", APP / "dist/main.js"],
    "bun": [WORK / "hono-bun"],
    "smelt": [APP / "dist-smelt/target/release/hono_crud"],
    "hand": [HERE / "reference/target/release/hono-reference"],
}
# Fixed request counts mean every run commits the same number of rows.
CASES = [
    ("GET", "/todos", "", 200, 40000),
    ("GET", "/todos/1", "", 200, 60000),
    ("GET", "/todos/abc", "", 400, 100000),
    ("GET", "/nope", "", 404, 100000),
    ("PATCH", "/todos/1", '{"done":true}', 200, 20000),
    ("POST", "/todos", '{"title":"bench"}', 201, 500),
]
STAMP = re.compile(rb"\d{4}-\d\d-\d\dT\d\d:\d\d:\d\d\.\d{3}Z")


@contextmanager
def server(name):
    with tempfile.TemporaryDirectory(dir=WORK) as tmp:
        with socket.socket() as sock:
            sock.bind(("127.0.0.1", 0))
            port = sock.getsockname()[1]
        env = dict(os.environ, PORT=str(port), NODE_ENV="production")
        cmd = ["taskset", "-c", os.getenv("SERVER_CPU", "2"), *SERVERS[name]]
        proc = subprocess.Popen(cmd, cwd=tmp, env=env)
        try:
            for _ in range(200):
                if proc.poll() is not None:
                    raise RuntimeError(f"{name} exited with {proc.returncode}")
                try:
                    socket.create_connection(("127.0.0.1", port), timeout=1).close()
                    break
                except OSError:
                    time.sleep(0.05)
            else:
                raise TimeoutError(name)
            yield port, proc.pid, Path(tmp) / "todos.db"
        finally:
            proc.terminate()
            proc.wait(timeout=10)


def request(port, method, path, body=""):
    conn = http.client.HTTPConnection("127.0.0.1", port, timeout=10)
    try:
        conn.request(
            method, path, body, {"Content-Type": "application/json"} if body else {}
        )
        response = conn.getresponse()
        data = response.read()
        if data and response.headers.get_content_type() != "application/json":
            raise ValueError((method, path, response.headers))
        return response.status, data
    finally:
        conn.close()


def probe(name):
    answers = []
    with server(name) as (port, _, _):
        for line in (HERE / "probe.sh").read_text().splitlines():
            if not line.startswith("req "):
                continue
            args = shlex.split(line)[1:]
            status, data = request(port, *args)
            # V8, JavaScriptCore and serde_json diagnose malformed JSON differently.
            if args[-1] == "{bad json":
                error = json.loads(data)["error"]
                if status != 500 or not isinstance(error, str) or not error:
                    raise ValueError((name, status, data))
                print(name, "malformed JSON diagnostic:", error, flush=True)
                data = b"<parser diagnostic>"
            answers.append((args, status, STAMP.sub(b"<ts>", data)))
    if len(answers) != 30:
        raise ValueError("review the changed probe sequence")
    return answers


def cpu(pid):
    # Linux process-wide utime and stime, including runtime worker threads.
    fields = Path(f"/proc/{pid}/stat").read_text().rsplit(")", 1)[1].split()
    return (int(fields[11]) + int(fields[12])) / os.sysconf("SC_CLK_TCK")


def load(port, method, path, body, status, count):
    cmd = [
        "taskset",
        "-c",
        os.getenv("LOADGEN_CPUS", "4-7,12-15"),
        os.getenv("OHA", "oha"),
        "-n",
        str(count),
        "-c",
        "32",
        "--no-tui",
        "--output-format",
        "json",
        "-m",
        method,
    ]
    if body:
        cmd.extend(["-T", "application/json", "-d", body])
    cmd.append(f"http://127.0.0.1:{port}{path}")
    result = json.loads(subprocess.check_output(cmd, timeout=180))
    if result["errorDistribution"] or result["statusCodeDistribution"] != {
        str(status): count
    }:
        raise RuntimeError(
            (cmd, result["errorDistribution"], result["statusCodeDistribution"])
        )
    return result


def seed(port):
    for i in range(1, 21):
        status, data = request(
            port, "POST", "/todos", json.dumps({"title": f"seed {i}"})
        )
        if status != 201 or json.loads(data)["id"] != i:
            raise ValueError(("seed", i, status, data))


def seeded_probe(name):
    with server(name) as (port, _, _):
        seed(port)
        for method, path, body, status, _ in CASES:
            code, data = request(port, method, path, body)
            if code != status:
                raise ValueError((name, method, path, code))
            yield method, path, STAMP.sub(b"<ts>", data)


def measure(name, iteration, output, smoke):
    with server(name) as (port, pid, db):
        seed(port)
        for method, path, body, status, count in CASES:
            if smoke:
                count = min(count, 100)
            warm = max(32, count // 2)
            load(port, method, path, body, status, warm)
            start = cpu(pid)
            result = load(port, method, path, body, status, count)
            seconds = cpu(pid) - start
            total = result["summary"]["total"]
            if method == "POST":
                with closing(sqlite3.connect(db)) as conn:
                    rows = conn.execute(
                        "SELECT COUNT(*) FROM todos WHERE title='bench'"
                    ).fetchone()[0]
                    if rows != warm + count:
                        raise ValueError((name, rows))
            else:
                code, data = request(port, method, path, body)
                if code != status or result["summary"]["totalData"] != count * len(
                    data
                ):
                    raise ValueError((name, path, code, data[:80], result["summary"]))
            row = {
                "engine": name,
                "round": iteration,
                "case": f"{method} {path}",
                "count": count,
                "rps": count / total,
                "cpu_us": seconds * 1e6 / count,
                "busy": seconds / total,
                "p50_ms": result["latencyPercentiles"]["p50"] * 1000,
                "p99_ms": result["latencyPercentiles"]["p99"] * 1000,
                "bytes": result["summary"]["totalData"],
                "load": os.getloadavg()[0],
            }
            print(json.dumps(row), file=output, flush=True)
            print(iteration, name, row["case"], round(row["rps"]), flush=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("out", type=Path)
    parser.add_argument("--smoke", action="store_true")
    args = parser.parse_args()
    expected = probe("node") + list(seeded_probe("node"))
    for name in ("bun", "smelt", "hand"):
        for actual, want in zip(
            probe(name) + list(seeded_probe(name)), expected, strict=True
        ):
            if actual != want:
                raise ValueError((name, actual, want))
    names = list(SERVERS)
    with args.out.open("x") as output:
        for i in range(1 if args.smoke else 5):
            offset = i % len(names)
            for name in names[offset:] + names[:offset]:
                measure(name, i, output, args.smoke)


if __name__ == "__main__":
    main()
