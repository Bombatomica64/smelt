"""A list stored in the field of a generic class is still that list."""

from enum import StrEnum


class Color(StrEnum):
    RED = "red"


class Box[T]:
    def __init__(self) -> None:
        self.items: list[T] = []

    def add(self, item: T) -> None:
        self.items.append(item)


def main() -> None:
    box = Box[str]()
    mine: list[str] = [Color.RED]
    box.items = mine
    mine.append("x")
    box.items.append("y")
    print(len(box.items), mine)


main()
