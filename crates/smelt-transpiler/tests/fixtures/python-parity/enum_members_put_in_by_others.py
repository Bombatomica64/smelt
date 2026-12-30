"""What one name of a list puts in it, its other names show with its class."""

from enum import StrEnum


class Color(StrEnum):
    RED = "red"
    BLUE = "blue"


class Box:
    def __init__(self, names: list[str]) -> None:
        self.names = names

    def fill(self) -> None:
        self.names.append(Color.BLUE)


def put(names: list[str]) -> None:
    names.append(Color.RED)


def put_deeper(names: list[str]) -> None:
    put(names)


def put_in_row(table: dict[str, list[str]]) -> None:
    row = table["a"]
    row.append(Color.RED)


given: list[str] = []
put(given)
given.append("x")
print(given, len(given))


def main() -> None:
    names = ["a"]
    other = names
    other.append(Color.BLUE)
    print(names)
    deep: list[str] = []
    put_deeper(deep)
    print(deep, [isinstance(name, Color) for name in deep])
    table: dict[str, list[str]] = {"a": []}
    put_in_row(table)
    print(table)
    boxed: list[str] = ["b"]
    Box(boxed).fill()
    print(boxed)
    seen: set[str] = set()
    mine = seen
    mine.add(Color.RED)
    print(seen, "red" in seen)


main()
