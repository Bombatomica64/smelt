"""A `TypedDict` and other values given to a function that takes any value."""

from typing import TypedDict


class Row(TypedDict):
    id: int
    name: str


def show(value: object) -> None:
    print(value)


rows: list[Row] = [{"id": n, "name": "n"} for n in range(3)]
counts: dict[str, int] = {}
for row in rows:
    row["id"] += 1
    counts["a"] = counts.get("a", 0) + row["id"]
show(rows)
show(rows[0])
show(counts)
