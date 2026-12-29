"""Walks, patterns, links, and the exception each failure raises."""

from collections import defaultdict
from collections.abc import Callable, Iterator
from pathlib import Path


def walk(root: Path) -> Iterator[Path]:
    for child in sorted(root.iterdir()):
        yield child
        if child.is_dir():
            yield from walk(child)


def find(root: Path, wanted: str) -> Path | None:
    for path in walk(root):
        if path.name == wanted:
            return path
    else:
        return None


def first(path: Path) -> str:
    with path.open() as handle:
        for line in handle:
            if line.strip():
                return line.strip()
    return ""


def by(key: Callable[[Path], str], paths: list[Path]) -> dict[str, list[Path]]:
    groups: defaultdict[str, list[Path]] = defaultdict(list)
    for path in paths:
        groups[key(path)].append(path)
    return dict(groups)


def guarded(action: Callable[[], object]) -> None:
    try:
        action()
    except (FileNotFoundError, NotADirectoryError) as error:
        print("path", error)
    except ValueError as error:
        print("value", error)
    except OSError as error:
        print("os", type(error).__name__, error.errno, error.strerror, error.filename)


root = Path("smelt-probe-four")
for name in [
    "src/a.py",
    "src/b.txt",
    "src/deep/c.py",
    "src/deep/.hidden.py",
    "data/a.md",
    "data/[x].md",
]:
    target = root / name
    target.parent.mkdir(parents=True, exist_ok=True)
    target.write_text(f"\n{name}\n")
print([str(path.relative_to(root)) for path in walk(root)])
print(find(root, "c.py"), find(root, "none"), first(root / "src/a.py"))
print(
    {
        key: [path.name for path in paths]
        for key, paths in by(
            lambda path: path.suffix, [p for p in walk(root) if p.is_file()]
        ).items()
    }
)
for pattern in [
    "*.py",
    "**/*.py",
    "src/*",
    "*/*.md",
    "**",
    "src/deep/../*.txt",
    "[ad]*",
    "data/[[]x].md",
    "src/?.py",
    "**/deep",
    "*/",
    "none/*",
]:
    print(pattern, sorted(str(path.relative_to(root)) for path in root.glob(pattern)))
print(
    sorted(path.name for path in root.rglob("*.py")),
    sorted(str(p) for p in root.rglob("deep/*")),
)
guarded(lambda: (root / "nope").read_text())
guarded(lambda: list((root / "nope").iterdir()))
guarded(lambda: (root / "src").rmdir())
guarded(lambda: (root / "src").write_text("x"))
guarded(lambda: list(root.glob("")))
guarded(lambda: (root / "src/a.py").rename(root / "nope/a.py"))
guarded(lambda: (root / "src/a.py/x").stat())
moved = (root / "src/a.py").replace(root / "src/z.py")
print(moved, moved.exists(), (root / "src/a.py").exists())
link = root / "link"
link.symlink_to("src")
print(
    link.is_symlink(),
    link.is_dir(),
    link.readlink(),
    link.resolve() == (root / "src").resolve(),
    (link / "z.py").read_text().strip(),
)
print(
    (root / "src/../data").resolve().relative_to(Path.cwd()),
    (root / "gone/../x").resolve().relative_to(Path.cwd()),
    Path("x").absolute() == Path.cwd() / "x",
)
print(
    sorted(str(p.relative_to(root)) for p in root.rglob("z.py")),
    sorted(str(p.relative_to(root)) for p in root.glob("link/*.py")),
)
link.unlink()
for path in sorted(walk(root), key=lambda item: len(item.parts), reverse=True):
    if path.is_dir():
        path.rmdir()
    else:
        path.unlink()
root.rmdir()
print(
    root.exists(),
    Path.home() == Path("~").expanduser(),
    Path("~/x").expanduser() == Path.home() / "x",
)
