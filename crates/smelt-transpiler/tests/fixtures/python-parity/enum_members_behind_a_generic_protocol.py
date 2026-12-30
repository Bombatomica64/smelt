"""A list read through a generic protocol is still that list."""

from enum import StrEnum
from typing import Protocol


class Color(StrEnum):
    RED = "red"


class Box[T]:
    def __init__(self) -> None:
        self.items: list[T] = []

    def add(self, item: T) -> None:
        self.items.append(item)


class Has[T](Protocol):
    items: list[T]


def fill(has: Has[str]) -> None:
    has.items.append(Color.RED)
    mine: list[str] = has.items
    mine.append("p")
    print(mine)


def main() -> None:
    box = Box[str]()
    fill(box)
    print(len(box.items))


main()
