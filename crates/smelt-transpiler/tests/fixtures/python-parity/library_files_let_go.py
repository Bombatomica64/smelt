"""Files no name holds: written and closed once the call they are made for is done."""

from pathlib import Path
from typing import TextIO

FOLDER = Path("smelt-let-go")
kept: list[TextIO] = []


def once(path: Path, text: str) -> str:
    open(path, "w").write(text)
    return open(path).read()


def counted(path: Path, text: str) -> str:
    written = path.open("w").write(text)
    return f"{written} {path.read_text()}"


def in_one_text(path: Path) -> str:
    return f"{open(path, 'w').write('abc')} {open(path).read()}"


def rebound(first: Path, second: Path) -> str:
    file = open(first, "w")
    file.write("one")
    file = open(second, "w")
    file.write("two")
    return open(first).read() + "|" + open(second).read() + "|"


def appended(path: Path) -> None:
    for part in ["a", "b", "c"]:
        path.open(mode="a").write(part)
        print(repr(path.read_text()))


def emit(lines: list[str], target: TextIO) -> int:
    return sum(target.write(line + "\n") for line in lines)


def keep(target: TextIO) -> TextIO:
    kept.append(target)
    target.write("kept")
    return target


def made(path: Path) -> TextIO:
    return open(path, "w")


def said(text: str) -> str:
    print("before the file:", (FOLDER / "order").exists())
    return text


def failing(path: Path) -> str:
    try:
        open(path, "w").write("x")
    except OSError as error:
        return type(error).__name__
    return path.read_text()


FOLDER.mkdir(exist_ok=True)
for old in FOLDER.iterdir():
    old.unlink()
print(once(FOLDER / "a", "alpha"))
print(counted(FOLDER / "b", "beta"))
print(in_one_text(FOLDER / "c"))
print(rebound(FOLDER / "d", FOLDER / "e"))
appended(FOLDER / "f")
print(emit(["one", "two"], open(FOLDER / "g", "w")), repr((FOLDER / "g").read_text()))
print("printed", 1, file=open(FOLDER / "h", "w"))
print(repr((FOLDER / "h").read_text()))
print(repr((FOLDER / "i").open("wb").write(b"\x00\x01")), (FOLDER / "i").read_bytes())
# A call that keeps the file leaves it open.
keep(open(FOLDER / "j", "w"))
print(kept[0].closed, repr((FOLDER / "j").read_text()))
kept[0].close()
print((FOLDER / "j").read_text())
made(FOLDER / "k").write("made")
print((FOLDER / "k").read_text())
print(emit([said("late")], open(FOLDER / "order", "w")), (FOLDER / "order").read_text())
print(failing(FOLDER / "missing" / "l"), failing(FOLDER / "l"))
for old in FOLDER.iterdir():
    old.unlink()
FOLDER.rmdir()
