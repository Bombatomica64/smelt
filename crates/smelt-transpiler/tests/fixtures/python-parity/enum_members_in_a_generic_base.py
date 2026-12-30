"""A list in the generic base of a class is still that list."""

from enum import StrEnum


class Color(StrEnum):
    RED = "red"


class Box[T]:
    def __init__(self) -> None:
        self.items: list[T] = []

    def add(self, item: T) -> None:
        self.items.append(item)


class Names(Box[str]):
    pass


def fill(box: Box[str]) -> None:
    box.items.append(Color.RED)


def main() -> None:
    names = Names()
    fill(names)
    mine: list[str] = names.items
    mine.append("x")
    print(len(names.items), mine)


main()
