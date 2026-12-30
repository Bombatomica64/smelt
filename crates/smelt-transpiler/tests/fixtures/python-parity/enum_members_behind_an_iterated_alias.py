"""Lists that an iterator of an aliased type answers."""

from collections.abc import Iterator
from enum import StrEnum


class Color(StrEnum):
    RED = "red"


type Rows = Iterator[list[str]]


class Table:
    def __init__(self) -> None:
        self.rows: list[list[str]] = [[Color.RED], []]

    def each(self) -> Rows:
        return iter(self.rows)


table = Table()
for row in table.each():
    row.append("x")
print(table.rows, table.rows[0][0] == "red")
