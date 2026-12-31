"""A type alias keeps the members of a `StrEnum` wherever it is named."""

from collections.abc import Callable
from enum import StrEnum
from typing import TypeAlias


class Color(StrEnum):
    RED = "red"
    BLUE = "blue"


type Name = str
type Names = list[Name]
type Table = dict[str, Names]
type Boxed[T] = list[T]
type Maybe = Names | None
type Handler = Callable[[str], str]
Old: TypeAlias = list[str]
Older = dict[str, list[str]]
Rows = Boxed[str]


class Shelf:
    def __init__(self, names: Names) -> None:
        self.names = names
        self.table: Table = {}


def show(name: Name) -> None:
    print(repr(name), isinstance(name, Color))


def put(names: Names) -> None:
    names.append(Color.RED)


def put_old(names: Old) -> None:
    names.append(Color.BLUE)


def put_boxed(names: Boxed[str]) -> None:
    names.append(Color.RED)


def fill(table: Older) -> None:
    table["a"] = [Color.BLUE]


def first(names: Maybe) -> str:
    if names is None:
        return "none"
    return repr(names[0])


def described(name: str) -> str:
    return repr(name)


def call(handler: Handler) -> None:
    print(handler(Color.RED), handler("x"))


def main() -> None:
    show(Color.RED)
    show("plain")
    kept: list[str] = ["a"]
    put(kept)
    put_old(kept)
    print(kept)
    boxed: list[str] = []
    put_boxed(boxed)
    print(boxed)
    rows: Rows = [Color.BLUE]
    print(rows, first([Color.RED]), first(None))
    table: dict[str, list[str]] = {}
    fill(table)
    print(table)
    shelf = Shelf(kept)
    shelf.names.append("end")
    shelf.table["k"] = kept
    print(shelf.table, len(kept))
    call(described)
    handlers: dict[str, Handler] = {"d": described}
    print(handlers["d"](Color.BLUE))


main()
