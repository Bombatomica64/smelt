"""A list in a `NamedTuple`, behind a lambda and in a sequence pattern."""

from collections.abc import Callable
from typing import NamedTuple
from enum import StrEnum


class Color(StrEnum):
    RED = "red"


class Row(NamedTuple):
    names: list[str]
    label: str


def make(add: Callable[[], list[str]]) -> list[str]:
    return add()


def with_default(names: list[str] | None = None) -> list[str]:
    names = names or []
    names.append(Color.RED)
    return names


kept: list[str] = ["a"]
row = Row(kept, Color.RED)
row.names.append(Color.RED)
print(row, kept)
make(lambda: kept).append("l")
print(kept)
print(with_default(kept), with_default())
match kept:
    case [first, *rest]:
        print(repr(first), rest)
    case _:
        pass
total = [*kept, *kept]
print(len(total), total[1:3])
