"""A list goes through an `Any` to a function whose type is an alias."""

from enum import StrEnum
from typing import Any


class Color(StrEnum):
    RED = "red"


type Names = list[str]


def put(names: Names) -> None:
    names.append(Color.RED)


kept: list[str] = []
lent: Any = kept
put(lent)
kept.append(Color.RED)
print(kept, len(kept))
