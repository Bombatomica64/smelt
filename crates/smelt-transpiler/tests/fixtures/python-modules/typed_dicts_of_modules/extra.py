"""A class made of one of another module."""

from typing import NotRequired, TypedDict

import rows
from rows import Row


class Wide(Row):
    size: NotRequired[int]


class Row2(TypedDict):
    id: str


def widen(row: Row, size: int) -> Wide:
    made: Wide = {**row, "size": size}
    return made


def levels(found: list[rows.Row]) -> list[str]:
    return [row["tag"]["level"] for row in found if "tag" in row]
