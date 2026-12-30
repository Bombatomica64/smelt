"""Collects files.

Second paragraph, indented.
"""

import argparse
import sys
from pathlib import Path

at_module_level = argparse.ArgumentParser()
at_module_level.add_argument("x")


def common(argv: list[str]) -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("source", help="input file")
    parser.add_argument(
        "files",
        nargs="*",
        metavar="FILE",
        help="one or more files, with a help text that is long enough to be wrapped over two lines",
    )
    parser.add_argument(
        "--root", type=Path, default=Path("default"), help="100%% of it"
    )
    parser.add_argument("--out-dir", type=Path, required=True)
    parser.add_argument("--dry-run", action="store_true", help="only say")
    parser.add_argument("--label", metavar="NAME")
    given = parser.parse_args(argv)
    if given.label:
        print("label", given.label)
    print(given.source, len(given.files), ",".join(given.files))
    print(given.root, given.out_dir, given.dry_run)
    if given.source == "stop":
        parser.error("cannot stop")


def short(argv: list[str]) -> None:
    parser = argparse.ArgumentParser()
    parser.add_argument("-v", "--verbose", action="store_true")
    parser.add_argument("-n", "--name")
    given = parser.parse_args(argv)
    print(given.verbose, given.name)


def number(argv: list[str]) -> None:
    parser = argparse.ArgumentParser()
    parser.add_argument("--count", type=int, default=3)
    given = parser.parse_args(argv)
    print(given.count + 1)


def choices(argv: list[str]) -> None:
    parser = argparse.ArgumentParser()
    parser.add_argument("--mode", choices=["a", "b"], default="a")
    given = parser.parse_args(argv)
    print(given.mode)


def append(argv: list[str]) -> None:
    parser = argparse.ArgumentParser()
    parser.add_argument("--item", action="append")
    given = parser.parse_args(argv)
    print(given.item)


def count(argv: list[str]) -> None:
    parser = argparse.ArgumentParser()
    parser.add_argument("-q", action="count", default=0)
    given = parser.parse_args(argv)
    print(given.q)


def maybe(argv: list[str]) -> None:
    parser = argparse.ArgumentParser()
    parser.add_argument("opt", nargs="?", default="d")
    given = parser.parse_args(argv)
    print(given.opt)


def some(argv: list[str]) -> None:
    parser = argparse.ArgumentParser()
    parser.add_argument("some", nargs="+")
    given = parser.parse_args(argv)
    print(given.some)


def commands(argv: list[str]) -> None:
    parser = argparse.ArgumentParser()
    subs = parser.add_subparsers(dest="cmd")
    one = subs.add_parser("one", help="the first")
    one.add_argument("x")
    given = parser.parse_args(argv)
    print(given.cmd)
    if given.cmd == "one":
        print(given.x)


def nothing(argv: list[str]) -> None:
    parser = argparse.ArgumentParser()
    parser.add_argument("--name", default=None)
    given = parser.parse_args(argv)
    print(given.name is None, given.name)


def named(argv: list[str]) -> None:
    parser = argparse.ArgumentParser(prog="tool", epilog="End.")
    parser.parse_args(argv)
    print("parsed")


def module_level(argv: list[str]) -> None:
    given = at_module_level.parse_args(argv)
    print(given.x)


PROGRAMS = {
    "common": common,
    "short": short,
    "number": number,
    "choices": choices,
    "append": append,
    "count": count,
    "maybe": maybe,
    "some": some,
    "commands": commands,
    "nothing": nothing,
    "named": named,
    "module_level": module_level,
}

if len(sys.argv) > 1:
    PROGRAMS[sys.argv[1]](sys.argv[2:])
else:
    print(sorted(PROGRAMS))
