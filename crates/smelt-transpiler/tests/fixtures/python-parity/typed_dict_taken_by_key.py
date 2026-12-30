"""A function handed straight to a builtin takes dictionaries as `TypedDict`s."""

from typing import Any, TypedDict


class Row(TypedDict):
    id: int


def bump(row: Row) -> int:
    row["id"] += 1
    return row["id"]


raw: list[Any] = [{"id": 1}, {"id": 0}]
print(sorted(raw, key=bump))
print(raw)
