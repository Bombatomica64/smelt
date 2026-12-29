"""A `TypedDict` that only code without types changes."""

from typing import Any, TypedDict


class Row(TypedDict):
    id: int
    name: str


def poke(value: Any) -> None:
    value["id"] = 5
    value["name"] = "p"


r: Row = {"id": 1, "name": "a"}
poke(r)
print(r["id"], r)
rows: list[Row] = [r]
poke(rows[0])
print(rows, r)
