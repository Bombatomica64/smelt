"""A list goes through functions and classes with type parameters."""

from collections.abc import Iterator
from enum import StrEnum


class Color(StrEnum):
    RED = "red"


def same[T](value: T) -> T:
    return value


def both[T](one: list[T], other: list[T]) -> list[T]:
    one.extend(other)
    return one


class Box[T]:
    def __init__(self, held: T) -> None:
        self.held = held

    def get(self) -> T:
        return self.held


class Store:
    def __init__(self) -> None:
        self.rows: list[tuple[str, list[str]]] = [("a", [Color.RED])]

    def __iter__(self) -> Iterator[tuple[str, list[str]]]:
        return iter(self.rows)


class Bare:
    def __init__(self) -> None:
        self.rows: list[tuple[str, list[str]]] = [("a", [Color.RED])]

    def __iter__(self):
        return iter(self.rows)


kept: list[str] = [Color.RED]
got = same(kept)
got.append("x")
print(kept, got)
kept: list[str] = [Color.RED]
joined = both(kept, ["y"])
joined.append("z")
print(kept, joined)
kept: list[str] = [Color.RED]
box = Box(kept)
box.get().append("w")
print(kept, box.held)
store = Store()
for key, cells in store:
    cells.append(Color.RED)
    print(cells)
print(store.rows)
store = Bare()
for key, cells in store:
    cells.append(Color.RED)
    print(cells)
print(store.rows)
