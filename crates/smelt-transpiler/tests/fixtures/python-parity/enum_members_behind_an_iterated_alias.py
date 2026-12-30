"""Lists that an iterator of an aliased type answers."""

from collections.abc import Iterator
from enum import StrEnum


class Color(StrEnum):
    RED = "red"


type Rows = Iterator[tuple[int, list[str]]]


class Table:
    def __init__(self) -> None:
        self.rows: list[tuple[int, list[str]]] = [(1, [Color.RED]), (2, [])]

    def each(self) -> Rows:
        return iter(self.rows)


table = Table()
for _, row in table.each():
    row.append("x")
print(table.rows, table.rows[0][1][0] == "red")
