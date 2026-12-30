"""A list unpacked from a tuple is still that list."""

from enum import StrEnum


class Color(StrEnum):
    RED = "red"


class Box[T]:
    def __init__(self) -> None:
        self.items: list[T] = []


def main() -> None:
    box = Box[str]()
    mine, count = box.items, 1
    mine.append(Color.RED)
    print(mine, count, len(box.items))


main()
