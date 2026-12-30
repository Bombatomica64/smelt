"""`os.path`: the text of a path, and what is at it."""

import os
import os.path as path
from os.path import join, splitext
from tempfile import TemporaryDirectory

SPELLINGS = [
    "",
    "/",
    "//",
    "///",
    "a",
    "a/",
    "a/b",
    "/a",
    "//a",
    "a//b",
    "./a",
    "a/./b",
    "a/../b",
    "../a",
    "/../a",
    "a/..",
    ".hidden",
    "a.b/c",
    "x.tar.gz",
    "...",
    "..a.b",
    "a.",
    "dir/.x.y",
]


def show_parts() -> None:
    for text in SPELLINGS:
        print(
            repr(text),
            path.split(text),
            path.dirname(text),
            path.basename(text),
            splitext(text),
            path.normpath(text),
            path.isabs(text),
        )


def show_joins() -> None:
    print(join("a"), join("a", "b"), join("a/", "b", "c.txt"))
    print(join("a", "/b"), join("a", "/b", "c"), repr(join("a", "")))
    print(repr(join("", "a")), join("a", "", "b"), join("a", "../b"))
    rest = ["x", "y"]
    print(join("top", *rest), os.sep.join(rest))


def show_relative() -> None:
    print(path.relpath("/a/b/c", "/a/d"), path.relpath("/a", "/a"))
    print(path.relpath("/a/b", "/a"), path.relpath("/", "/a/b"))
    print(path.relpath("one/two"), path.relpath("one/two", "one/three"))
    try:
        path.relpath("")
    except ValueError as error:
        print("ValueError", error)
    print(path.abspath("/a/./b/../c"))
    print(path.abspath("one") == join(os.getcwd(), "one"))


def show_files(folder: str) -> None:
    file = join(folder, "one.txt")
    with open(file, "w") as out:
        out.write("four")
    link = join(folder, "link")
    os.symlink(file, link)
    broken = join(folder, "broken")
    os.symlink(join(folder, "nothing"), broken)
    for name in ["one.txt", "link", "broken", "nothing", "."]:
        at = join(folder, name)
        print(
            name,
            path.exists(at),
            path.lexists(at),
            path.isfile(at),
            path.isdir(at),
            path.islink(at),
        )
    print(path.getsize(file), os.readlink(link) == file)
    try:
        path.getsize(join(folder, "nothing"))
    except FileNotFoundError as error:
        print(error.errno, error.strerror, error.filename == join(folder, "nothing"))


show_parts()
show_joins()
show_relative()
with TemporaryDirectory() as made:
    show_files(made)
