"""A `str` parameter keeps the member it puts in a container, also where the types are quoted."""

from collections.abc import Iterator
from enum import StrEnum
from typing import Any


class Color(StrEnum):
    RED = "red"
    BLUE = "blue"


def put(names: list[str], what: str) -> None:
    names.append(what)


def through(names: list[str], what: str) -> None:
    put(names, what)


def stored(table: "dict[str, float]", key: "str", value: float) -> None:
    table[key] = value


def each(names: list[str]) -> Iterator[str]:
    yield from names


def main() -> None:
    names: list[str] = ["x"]
    put(names, Color.RED)
    through(names, Color.BLUE)
    print(names)
    anything: Any = names
    anything.append(Color.RED)
    print(names, len(names))
    table: dict[str, float] = {}
    stored(table, Color.RED, 1)
    stored(table, "k", 2.5)
    print(table, isinstance(table["k"], int))
    print([name for name in each([Color.RED, "y"])])


main()
