"""Command lines read by `argparse`: options, subcommands, help and errors."""

import argparse
import sys
from collections.abc import Sequence
from pathlib import Path


def build() -> argparse.ArgumentParser:
    """Options of the common kinds."""
    parser = argparse.ArgumentParser(
        prog="tool",
        description="A tool with several options, whose description is long enough to be wrapped.",
        epilog="That is all.",
    )
    parser.add_argument("source", type=Path, help="where to read")
    parser.add_argument("names", nargs="*", help="the names")
    parser.add_argument(
        "--count", type=int, default=3, help="how many (default: %(default)s)"
    )
    parser.add_argument("--ratio", type=float, default=0.5)
    parser.add_argument("--out", type=Path, metavar="FILE")
    parser.add_argument("--mode", choices=["fast", "slow"], default="fast")
    parser.add_argument("-v", "--verbose", action="store_true")
    parser.add_argument("--no-color", dest="color", action="store_false")
    return parser


def show(words: list[str]) -> None:
    """Read `words` and print each option at its type."""
    args = build().parse_args(words)
    print(args.source, args.names, args.count + 1, args.ratio * 2, args.mode)
    print(args.verbose, args.color, args.out)
    if args.out is not None:
        print(args.out.suffix)


def show_actions(words: list[str]) -> None:
    """The actions that collect, count and choose."""
    shared = argparse.ArgumentParser(add_help=False)
    shared.add_argument("--root", default="here")
    parser = argparse.ArgumentParser(prog="more", parents=[shared])
    parser.add_argument("-l", "--log", action="append", default=[], help="one more")
    parser.add_argument("-q", action="count", default=0)
    parser.add_argument("--level", action="store_const", const=9, default=1)
    parser.add_argument("--cache", action=argparse.BooleanOptionalAction, default=True)
    parser.add_argument("--pair", nargs=2, type=int, default=[0, 0])
    parser.add_argument("--maybe", nargs="?", const="given", default="absent")
    group = parser.add_argument_group("output", "how it is written")
    either = group.add_mutually_exclusive_group()
    either.add_argument("--json", action="store_true", help="as JSON")
    either.add_argument("--text", action="store_true", help="as text")
    args = parser.parse_args(words)
    print(args.root, args.log, args.q, args.level, args.cache)
    print(args.pair, args.maybe, args.json, args.text)
    if not words:
        print(parser.format_help())


def add(args: argparse.Namespace) -> int:
    """The command `add`."""
    print("add", args.left + args.right)
    return 0


def greet(args: argparse.Namespace) -> int:
    """The command `greet`."""
    print("hello", args.name, args.times)
    return args.times


def parse(argv: Sequence[str] | None = None) -> argparse.Namespace:
    """A program with commands."""
    parser = argparse.ArgumentParser(prog="calc")
    commands = parser.add_subparsers(dest="command", required=True)
    adding = commands.add_parser("add", help="add two numbers")
    adding.add_argument("left", type=int)
    adding.add_argument("right", type=int)
    adding.set_defaults(func=add)
    greeting = commands.add_parser("greet", help="say hello")
    greeting.add_argument("--name", required=True)
    greeting.add_argument("--times", type=int, default=1)
    greeting.set_defaults(func=greet)
    return parser.parse_args(argv)


def refused(what: str, words: list[str]) -> None:
    """Print the status of a command line that is refused."""
    try:
        if what == "tool":
            show(words)
        elif what == "more":
            show_actions(words)
        else:
            parse(words)
    except SystemExit as stop:
        print(what, words, "stopped", stop.code)


def main() -> int:
    """Read several command lines."""
    if len(sys.argv) > 1:
        show(sys.argv[1:])
        return 0
    show(["a/b.txt"])
    show(["a", "x", "y", "--count", "7", "--out=o.json", "--mode", "slow", "-v"])
    show(["--no-color", "a", "--rat", "1.5", "--", "-z"])
    print(build().format_help())
    print(build().format_usage())
    show_actions([])
    show_actions(["-l", "a", "--log=b", "-qqq", "--level", "--no-cache", "--maybe"])
    show_actions(["--pair", "4", "5", "--maybe", "x", "--json", "--root", "r"])
    for words in (["add", "2", "3"], ["greet", "--name", "Ann", "--times", "4"]):
        args = parse(words)
        print(args.command, args.func(args))
    print(parse(("add", "5", "6")).left)
    refused("tool", [])
    refused("tool", ["a", "--mode", "other"])
    refused("tool", ["a", "--count", "many"])
    refused("tool", ["a", "--unknown"])
    refused("tool", ["--help"])
    refused("more", ["--json", "--text"])
    refused("more", ["--pair", "1"])
    refused("calc", ["greet"])
    refused("calc", ["other"])
    return 0


if __name__ == "__main__":
    sys.exit(main())
