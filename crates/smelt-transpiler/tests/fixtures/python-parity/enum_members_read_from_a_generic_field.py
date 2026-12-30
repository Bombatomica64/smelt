"""A list read from the field of a generic class is still that list."""

from enum import StrEnum


class Color(StrEnum):
    RED = "red"


class Box[T]:
    def __init__(self) -> None:
        self.items: list[T] = []
        self.table: dict[str, list[T]] = {}

    def add(self, item: T) -> None:
        self.items.append(item)

    def all(self) -> list[T]:
        return self.items

    def share(self, items: list[T]) -> None:
        self.items = items


def main() -> None:
    box = Box[str]()
    box.add(Color.RED)
    mine: list[str] = box.items
    mine.append("x")
    box.items.append("y")
    print(box.items == mine, len(box.items), mine)


main()
