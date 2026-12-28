"""Read a file name and an optional label."""

import argparse
from pathlib import Path


def run(argv: list[str]) -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("source", help="input file")
    parser.add_argument("--short-name", help="name to display")
    options = parser.parse_args(argv)
    print(options.source)
    if options.short_name:
        print(options.short_name.upper())
    else:
        print("unnamed")


run(["-", "--short-name", "example"])
run(["my file"])


def paths(argv: list[str]) -> None:
    parser = argparse.ArgumentParser(description=__doc__.split(".")[0])
    label = "file"
    parser.add_argument("files", nargs="*", metavar="FILE", help=f"one or more {label}s")
    parser.add_argument("--root", type=Path, default=Path("default"))
    parser.add_argument("--out", type=Path, required=True)
    parser.add_argument("--dry-run", action="store_true")
    options = parser.parse_args(argv)
    print(str(options.root / options.out), options.dry_run)
    print(",".join(options.files))


paths(["--out", "a"])
paths(["--root", "dir", "--dry-run", "--out", "b", "first", "second"])
