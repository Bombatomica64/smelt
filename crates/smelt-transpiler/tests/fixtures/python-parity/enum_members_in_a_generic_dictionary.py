"""A dictionary whose keys and values keep other classes is still that dictionary."""

from collections import deque
from collections.abc import Iterator
from enum import StrEnum


class Color(StrEnum):
    RED = "red"


class Box[T]:
    def __init__(self) -> None:
        self.items: list[T] = []
        self.seen: set[T] = set()
        self.queue: deque[T] = deque()
        self.table: dict[str, T] = {}
        self.rows: list[list[T]] = []
        self.next: Box[T] | None = None

    def each(self) -> Iterator[list[T]]:
        yield self.items
        yield from self.rows


def main() -> None:
    box = Box[str]()
    table: dict[str, str] = box.table
    table["a"] = Color.RED
    box.table["b"] = "y"
    print(len(box.table), table)


main()
