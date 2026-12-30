"""A list with two names stays one list where its items keep their class."""

from enum import StrEnum


class Color(StrEnum):
    RED = "red"


def main() -> None:
    kept: list[str] = [Color.RED]
    other = kept
    other.append("plain")
    print(kept, len(kept))
    table: dict[str, list[str]] = {"a": [Color.RED]}
    row = table["a"]
    row.append("x")
    print(table)


def look(names: list[str]) -> None:
    mine = names
    mine.append("y")
    for name in names:
        print(isinstance(name, Color))


main()
given: list[str] = [Color.RED]
look(given)
print(len(given), given)
