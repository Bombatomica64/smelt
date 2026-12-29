"""Text files and folders: write, read, walk, remove, and what the failures say."""

from pathlib import Path


def listed(root: Path) -> list[str]:
    return sorted(path.relative_to(root).as_posix() for path in root.rglob("*"))


root = Path("smelt-probe-dir")
(root / "a" / "b").mkdir(parents=True, exist_ok=True)
(root / "a" / "one.txt").write_text("one\ntwo\r\nthree")
(root / "a" / "b" / "two.py").write_text("é = 1\n", encoding="utf-8")
(root / "top.py").touch()
print(listed(root))
print(
    sorted(str(path) for path in root.glob("**/*.py")),
    sorted(path.name for path in root.iterdir() if path.is_dir()),
)
print(
    repr((root / "a/one.txt").read_text()),
    repr((root / "a/one.txt").read_text(newline="")),
)
with open(root / "log.txt", "a", encoding="utf-8") as handle:
    handle.write("first\n")
    print(handle.name, handle.mode, handle.closed, handle)
print(handle.closed)
with (root / "log.txt").open("a") as handle:
    print("second", "line", file=handle)
with open(root / "log.txt") as handle:
    for line in handle:
        print(repr(line))
with open(root / "log.txt") as handle:
    print(repr(handle.readline()), handle.readlines(), repr(handle.read()))
data = (root / "a/b/two.py").read_bytes()
print(data, len(data), data.decode())
(root / "copy.bin").write_bytes(data)


def attempt(name: str) -> None:
    try:
        print(len((root / name).read_text()))
    except FileNotFoundError as error:
        print("missing", error)
    except IsADirectoryError as error:
        print("directory", error)
    except OSError as error:
        print("other", error, repr(error))


attempt("log.txt")
attempt("nope")
attempt("a")
attempt("log.txt/x")
try:
    open(root / "log.txt").write("x")
except OSError as error:
    print(type(error).__name__, error)
try:
    handle.read()
except ValueError as error:
    print(error)
left = open(root / "left.txt", "w")
left.write("kept")
print((root / "left.txt").read_text() == "")
left.flush()
print((root / "left.txt").read_text())
for path in sorted(root.rglob("*"), reverse=True):
    if path.is_dir():
        path.rmdir()
    elif path.name != "left.txt":
        path.unlink()
print(listed(root), root.exists())
left.close()
(root / "left.txt").unlink()
root.rmdir()
print(root.exists(), list(root.glob("*")))
