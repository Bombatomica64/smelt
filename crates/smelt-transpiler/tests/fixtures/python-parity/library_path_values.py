"""Paths in classes, unions, callbacks, defaults and containers."""

from dataclasses import dataclass, field
from pathlib import Path
from typing import Any

ROOT = Path(__file__).parent.parent
HERE: Path = Path("a") / "b"


@dataclass(frozen=True)
class Entry:
    path: Path
    size: int = 0
    tags: list[Path] = field(default_factory=list)

    def named(self) -> str:
        return self.path.name


class Tree:
    base = Path("base")

    def __init__(self, root: Path | str, extra: Path = Path("extra")) -> None:
        self.root = Path(root)
        self.extra = extra
        self.seen: dict[Path, list[str]] = {}

    def add(self, name: str) -> "Tree":
        self.seen.setdefault(self.root / name, []).append(name)
        return self

    @property
    def deepest(self) -> Path:
        return max(self.seen, key=lambda path: len(path.parts))


class Holder:
    def __init__(self, text: str) -> None:
        self.text = text

    def __fspath__(self) -> str:
        return self.text


def pick(flag: bool) -> Path | None:
    return HERE if flag else None


def kind(value: Path | str | int) -> str:
    if isinstance(value, Path):
        return f"path {value.name}"
    if isinstance(value, str):
        return f"text {value}"
    return f"number {value}"


def matched(value: object) -> str:
    match value:
        case Path():
            return "path"
        case bytes():
            return "bytes"
        case _:
            return "other"


def said(text: str) -> str:
    print("asked", text)
    return text


entry = Entry(Path("x/y.py"), 3)
print(
    entry,
    entry.named(),
    entry == Entry(Path("x//y.py"), 3),
    hash(entry.path) == hash(Path("x/./y.py")),
)
tree = Tree("top").add("a").add("b/c").add("a")
print(tree.seen, tree.deepest, tree.extra, Tree.base / "z", tree.root)
print(kind(HERE), kind("s"), kind(4), matched(HERE), matched(b""), matched(3))
print(
    pick(True),
    pick(False),
    (pick(True) or ROOT).name,
    (pick(False) or Path("c")).with_suffix(".d"),
)
print(
    list(map(Path, ["a", "b/"])),
    [str(part) for part in map(str, [Path("q")])],
    sorted([Path("b"), Path("a")], reverse=True),
)
print(
    sorted({Path("b"), Path("a"), Path("./a")}),
    Path("a") in {Path("a")},
    min(Path("b"), Path("a")),
)
parts = ["a", "b", "c"]
print(Path(*parts), Path("z", *parts), Path("/x").joinpath(*parts))
print(Path(Holder("held")), Path("a") / Holder("b").text)
anything: Any = {"path": HERE}
print(Path(anything["path"]), Path("r") / anything["path"], anything)
print(
    f"{HERE}",
    f"{HERE!r}",
    "%s" % HERE,
    "{}".format(HERE),
    str(HERE),
    repr([HERE]),
    "-".join(str(p) for p in HERE.parents),
)
print({"a": HERE}, (HERE, 1), type(HERE).__name__, bool(HERE), HERE is HERE)
first, *rest = [Path("1"), Path("2"), Path("3")]
print(first, rest)
copies = {p.stem: p for p in [Path("k.x"), Path("l.y")]}
print(copies, Path("k.x").suffix in (".x", ".z"))
print(Path("m", *[Path("n"), "o"]), Path(*map(str, [1, 2])))
print(Path(said("a/b")).relative_to(walk_up=bool(said("")), other=said("a")))
