"""A list declared through an alias keeps the text alone (`docs/python-differences.md`)."""

from enum import StrEnum


class Color(StrEnum):
    RED = "red"


type Names = list[str]


def put(names: Names) -> None:
    names.append(Color.RED)


kept: list[str] = []
put(kept)
kept.append("x")
print(kept, len(kept))
