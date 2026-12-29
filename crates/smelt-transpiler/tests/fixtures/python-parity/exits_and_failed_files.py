"""A program that exits with a status and raises for its files, by the paths its command line and its commands take."""

import argparse
import subprocess
import sys
from pathlib import Path


def read(path: Path) -> str:
    try:
        return path.read_text(encoding="utf-8")
    except FileNotFoundError as error:
        print(type(error).__name__, error.errno, error.filename)
        sys.exit(3)
    finally:
        print("read", path)


def size(word: str) -> int:
    print("size", word)
    return len(word)


def pick(words: list[str]) -> None:
    for word in words:
        if count := size(word):
            print("then", count)
        elif more := size(word + "x"):
            print("elif", more, count)
        print(count)


def run(argv: list[str]) -> None:
    parser = argparse.ArgumentParser(description="Reads a file")
    parser.add_argument("file", type=Path)
    parser.add_argument("--out", type=Path, default=Path("out") / "report.md")
    given = parser.parse_args(argv)
    print(given.file, given.out.parent, given.out.with_suffix(".txt").name)
    try:
        print(read(given.file))
    except SystemExit as error:
        print(repr(error), error.args)


run(["missing/./input.txt"])
try:
    raise OSError(2, "none", "kept")
except OSError as error:
    print(repr(error), error.filename)
for status in (SystemExit("text"), SystemExit(None), SystemExit(True)):
    print(repr(status), str(status))
echo = subprocess.run(
    [Path("/bin") / "echo", "a b", "c"], capture_output=True, text=True
).stdout
print(echo.split())
joined = b"ab" + b"\xff"
joined += b"c"
print(joined, len(joined))
pick(["a", ""])
