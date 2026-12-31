"""A list declared through an alias keeps the members put in it by either name."""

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
