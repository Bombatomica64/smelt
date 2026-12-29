"""What a path is: CPython's normal form, its parts, joins, order and hash."""

from pathlib import Path


def show(path: Path) -> None:
    print(
        str(path),
        repr(path),
        path.parts,
        repr(path.name),
        repr(path.stem),
        repr(path.suffix),
        path.suffixes,
    )
    print(
        path.parent,
        path.is_absolute(),
        repr(path.anchor),
        repr(path.root),
        [str(above) for above in path.parents],
    )


for text in [
    "a/./b/",
    "//x",
    "///x",
    "//x//y",
    "a/../b",
    "..",
    ".",
    "",
    "/",
    "//",
    "./a",
    "a//b",
    "a.tar.gz",
    ".bashrc",
    "a.",
    "..a",
    "a..b",
    ".a.b",
    "...",
    "...a",
    "a/..",
    "/..",
    "a b.txt/",
]:
    show(Path(text))
for left, right in [
    ("a", "b"),
    ("a", "/b"),
    ("a", ""),
    ("", "b"),
    ("a", "../b"),
    ("/a", "//b"),
    ("//a", "b"),
    ("//a", "/b"),
    (".", "."),
    ("a/", "./b"),
]:
    print(
        left,
        right,
        Path(left) / right,
        left / Path(right),
        Path(left, right),
        Path(left).joinpath(right),
    )
print(Path("a", "b"), Path("a", str(Path("b")), "/c"), Path("a").joinpath("b", "c"))
print(Path("a/b") == Path("a//b/."), Path("//a") == Path("/a"), Path("a") != Path("b"))
names = [
    Path("a/b"),
    Path("a-b"),
    Path("a"),
    Path("a.b"),
    Path("a/b/c"),
    Path("a b"),
    Path("//z"),
    Path("/z"),
]
print([str(path) for path in sorted(names)], max(names), Path("a") < Path("b"))
found = {Path("a"): 1, Path("b"): 2}
print(found[Path("./a")], Path("b") in found, len({Path("a"), Path("a/")}), found)


def tried(path: Path, other: str) -> None:
    try:
        print(path.relative_to(other))
    except ValueError as error:
        print(error)


tried(Path("a/b"), "a")
tried(Path("a/b"), "c")
tried(Path("a"), "a/b")
tried(Path("/a"), "a")
print(Path("a/b").relative_to("a/c", walk_up=True))
print(
    Path("a/b.x").with_suffix(".y"),
    Path("a/b.x").with_name("z"),
    Path("a/b.x").with_stem("z"),
    Path("a/b").with_suffix(""),
)
for suffix in ["y", "."]:
    try:
        print(Path("a/b.x").with_suffix(suffix))
    except ValueError as error:
        print(error)
for name in ["", ".", "z/y", "ok"]:
    try:
        print(Path("/").with_name(name))
    except ValueError as error:
        print(error)
print(
    Path("a/b.py").match("*.py"),
    Path("a/b.py").full_match("a/*.py"),
    Path("a/b/c.py").full_match("**/*.py"),
    Path("a/b").is_relative_to("a"),
)
print(Path("/a b/c").as_uri(), f"{Path('x/y')!s:>6}|{Path('x/y')}")
here = Path("base")
here /= "more"
print(here, here.parent.parent.name == "")
