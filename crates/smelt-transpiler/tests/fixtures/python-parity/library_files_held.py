"""Files in fields, parameters and containers, and one the program leaves open."""

import io
from pathlib import Path
from typing import BinaryIO, TextIO


class Log:
    def __init__(self, path: Path) -> None:
        self.path = path
        self.file = path.open("w", encoding="utf-8")
        self.count = 0

    def __enter__(self) -> "Log":
        return self

    def __exit__(self, *exc: object) -> None:
        self.file.close()

    def say(self, text: str) -> None:
        self.count += 1
        self.file.write(f"{self.count}: {text}\n")


def emit(target: TextIO, lines: list[str]) -> int:
    return sum(target.write(line + "\n") for line in lines)


def head(source: BinaryIO, count: int) -> bytes:
    return source.read(count)


def longest(path: Path) -> str:
    with path.open() as handle:
        return max(handle, key=len).strip()


def parse(path: Path) -> dict[str, int]:
    found: dict[str, int] = {}
    with open(path) as handle:
        next(handle)
        for number, line in enumerate(handle, 2):
            name, _, value = line.rstrip().partition("=")
            if not name:
                continue
            found[name] = int(value) + number
    return found


root = Path("smelt-probe-three")
root.mkdir(parents=True, exist_ok=True)
with Log(root / "log") as log:
    log.say("one")
    log.say("due è")
print(log.file.closed, log.count, (root / "log").read_text(encoding="utf-8"))
with open(root / "out", "w") as handle:
    print(emit(handle, ["a", "bcd", "ef"]))
    print(handle.tell(), handle.writable(), handle.readable())
print(longest(root / "out"), len((root / "out").read_text().splitlines()))
with open(root / "out", "rb") as raw:
    print(head(raw, 3), list(raw), raw.closed)
(root / "conf").write_text("header\na=1\n\nb=2\n")
print(parse(root / "conf"))
files: list[TextIO] = [open(root / name) for name in ("log", "out")]
for file in files:
    print(file.readline().strip(), file.name)
    file.close()
(root / "latin").write_bytes("caffè\n".encode("latin-1"))
print((root / "latin").read_text(encoding="latin-1"), end="")
try:
    (root / "latin").read_text()
except UnicodeDecodeError as error:
    print(error)
print(
    repr((root / "latin").read_text(errors="replace")),
    repr((root / "latin").read_text("utf-8", "ignore")),
)
try:
    open(root / "bad", "w", encoding="ascii").write("è")
except UnicodeEncodeError as error:
    print(error)
try:
    open(root / "out").write("x")
except io.UnsupportedOperation as error:
    print("unsupported", error)
big = root / "big"
with open(big, "w") as handle:
    for number in range(50000):
        handle.write(f"{number}\n")
print(
    big.stat().st_size,
    big.stat().st_mtime > 1e9,
    len(big.read_bytes()),
    sum(int(line) for line in open(big)),
)
with open(big) as handle:
    text = handle.read(5)
    print(repr(text), repr(handle.read(3)), repr(handle.readline()))
for path in sorted(root.iterdir()):
    path.unlink()
root.rmdir()
left = open("/dev/stdout", "w")


def leave(text: str) -> None:
    left.write(text)


leave("written when the program ends\n")
print("done", root.exists())
