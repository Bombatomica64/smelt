"""Binary files and `bytes`, modes, encodings, new lines, and files that are not there."""

from pathlib import Path
from typing import Any


def failing(path: Path) -> None:
    with open(path, "w") as handle:
        handle.write("before")
        raise RuntimeError("stopped")


def first_line(path: str | Path) -> str:
    with open(path) as handle:
        return next(handle, "nothing")


root = Path("smelt-probe-two")
root.mkdir()
target = root / "data.bin"
with open(target, "wb") as binary:
    print(binary.write(b"ab\x00\xff\n'q'"), binary.mode, binary.name)
with target.open("rb") as binary:
    print(
        binary.read(2),
        binary.tell(),
        binary.read(),
        binary.read(),
        binary.seek(1),
        binary.readline(),
    )
raw = target.read_bytes()
print(
    raw,
    len(raw),
    bool(raw),
    bool(b""),
    b"ab" in raw,
    raw == b"ab",
    raw.startswith(b"ab"),
    raw + b"!",
    raw.hex(),
)
print(
    "è€".encode(),
    "è".encode("latin-1"),
    "a".encode("ascii"),
    b"\xc3\xa8".decode("utf-8"),
    b'it\'s "x"',
    b"it's",
    b"\t\\\x7f",
)
try:
    raw.decode()
except UnicodeDecodeError as error:
    print(type(error).__name__, error)
try:
    "è".encode("ascii")
except UnicodeEncodeError as error:
    print(error)
print(
    b"a\xff".decode(errors="replace") == "a�", repr(b"a\xff".decode("utf-8", "ignore"))
)
try:
    failing(root / "part.txt")
except RuntimeError as error:
    print(error, (root / "part.txt").read_text())
print(repr(first_line(root / "part.txt")), repr(first_line(str(root / "part.txt"))))
(root / "empty").write_text("")
print(repr(first_line(root / "empty")))
with open(root / "nl.txt", "w", newline="") as handle:
    handle.write("a\r\nb\rc\n")
print((root / "nl.txt").read_bytes(), repr((root / "nl.txt").read_text()))
with open(root / "nl.txt", newline="") as handle:
    print(list(handle))
with open(root / "nl.txt", "w", newline="\r\n") as handle:
    handle.write("a\nb\n")
print((root / "nl.txt").read_bytes())
with open(root / "nl.txt", "r+") as handle:
    print(repr(handle.readline()))
    handle.seek(0)
    handle.write("Z")
print((root / "nl.txt").read_bytes())
try:
    open(root / "nl.txt", "x")
except FileExistsError as error:
    print(error)
stat_like: Any = root / "nl.txt"
print(
    isinstance(stat_like, Path),
    isinstance(stat_like, str),
    stat_like,
    [stat_like],
    str(stat_like) == str(root / "nl.txt"),
)
kept: list[Any] = [Path("a"), b"x", 1]
print(kept, Path("a") in kept, b"x" in kept, kept[0] == Path("./a"))
lines = [line.rstrip("\n") for line in open(root / "nl.txt")]
print(
    lines,
    sum(1 for _ in open(root / "nl.txt")),
    any("b" in line for line in open(root / "nl.txt")),
    dict(enumerate(open(root / "nl.txt"))),
)
with open(root / "one", "w") as one, open(root / "two", "w") as two:
    one.writelines(["x\n", "y\n"])
    print("a", "b", sep="-", end="!", file=two, flush=True)
print((root / "one").read_text(), (root / "two").read_text())
maybe: Path | None = root / "one" if len(raw) > 3 else None
if maybe and maybe.exists():
    print(maybe.name, maybe.is_file(), maybe.is_dir())
names = {path.name: path for path in root.iterdir()}
for name in sorted(names):
    names[name].unlink()
    print(name, names[name].exists())
(root / "gone").unlink(missing_ok=True)
try:
    (root / "gone").unlink()
except FileNotFoundError as error:
    print(error.errno, error.strerror, error.filename)
(root / "a").mkdir()
try:
    (root / "a").mkdir()
except FileExistsError as error:
    print(error)
(root / "a").rename(root / "b")
print([path.name for path in root.iterdir()])
(root / "b").rmdir()
root.rmdir()
# What a full disk does not take still waits: `close` raises again, and closes.
full = open("/dev/full", "w")
full.write("x")
for is_closing in [False, True, True]:
    try:
        if is_closing:
            full.close()
        else:
            full.flush()
        print("done", full.closed)
    except OSError as error:
        print(error.errno, error.args, full.closed)
