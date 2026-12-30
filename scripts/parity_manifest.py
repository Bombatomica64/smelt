#!/usr/bin/env python3
"""Name and merge the parity manifests that CI shares between runs.

A parity manifest lists the parity checks that ran and passed: one header line
(key schema, test harness, compiler), then one SHA-256 key per line. The tests
write and read it (crates/smelt-transpiler/tests/common/parity_cache.rs); this
script only names its cache entry and merges the shards' files.

Usage:
  parity_manifest.py cache-prefix
      Print `prefix=parity-manifest-<schema>-<rustc hash>-` for this checkout
      and the `rustc` on PATH.
  parity_manifest.py merge --out PATH SHARD...
      Write the sorted union of the shard manifests to PATH and print the same
      `prefix=` line, read from their header.
"""

from __future__ import annotations

import argparse
import hashlib
import re
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
KEY_SOURCE = ROOT / "crates/smelt-transpiler/tests/common/parity_cache.rs"
SCHEMA = re.compile(r'^const CRATE_CACHE_SCHEMA: &str = "([\w-]+)";$', re.MULTILINE)
HEADER = re.compile(r"# smelt-parity-manifest ([\w-]+) harness:[0-9a-f]{64} rustc:([0-9a-f]{64})")
KEY = re.compile(r"[0-9a-f]{64}")


def cache_prefix(schema: str, rustc_hash: str) -> str:
    """The cache key prefix of every manifest one schema and compiler can read."""
    return f"parity-manifest-{schema}-{rustc_hash[:16]}-"


def current_prefix(source: str, rustc_version: bytes) -> str:
    """The prefix for the key source text and the `rustc -vV` output given."""
    match = SCHEMA.search(source)
    if not match:
        sys.exit(f"no CRATE_CACHE_SCHEMA in {KEY_SOURCE.relative_to(ROOT)}")
    return cache_prefix(match.group(1), hashlib.sha256(rustc_version).hexdigest())


def merge(texts: dict[str, str]) -> tuple[str, str]:
    """Merge manifests, `{name: text}`; return the merged text and its prefix.

    Stops on a shard that recorded nothing, on a header that differs between
    shards, and on a line that is no key: each means the shards did not run
    what the manifest would claim.
    """
    headers = set()
    keys = set()
    for name, text in texts.items():
        header, *lines = text.splitlines() or [""]
        if not HEADER.fullmatch(header):
            sys.exit(f"{name}: `{header}` is not a manifest header")
        if not lines:
            sys.exit(f"{name}: lists no key")
        for line in lines:
            if not KEY.fullmatch(line):
                sys.exit(f"{name}: `{line}` is not a key")
        headers.add(header)
        keys.update(lines)
    if len(headers) != 1:
        sys.exit(f"the shards have {len(headers)} different headers: {sorted(headers)}")
    header = headers.pop()
    return "\n".join([header, *sorted(keys)]) + "\n", cache_prefix(*HEADER.fullmatch(header).groups())


def main() -> int:
    """Parse the command line and dispatch."""
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    sub = parser.add_subparsers(dest="command", required=True)
    sub.add_parser("cache-prefix")
    merge_parser = sub.add_parser("merge")
    merge_parser.add_argument("--out", type=Path, required=True)
    merge_parser.add_argument("shards", type=Path, nargs="+")
    args = parser.parse_args()
    if args.command == "cache-prefix":
        version = subprocess.run(["rustc", "-vV"], check=True, capture_output=True).stdout
        print(f"prefix={current_prefix(KEY_SOURCE.read_text(encoding='utf-8'), version)}")
        return 0
    text, prefix = merge({str(path): path.read_text(encoding="utf-8") for path in args.shards})
    args.out.parent.mkdir(parents=True, exist_ok=True)
    args.out.write_text(text, encoding="utf-8")
    print(f"{len(args.shards)} shard(s), {text.count(chr(10)) - 1} keys, {len(text)} bytes", file=sys.stderr)
    print(f"prefix={prefix}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
