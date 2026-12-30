"""Rows other modules make, read and extend."""

from typing import Literal, NotRequired, TypedDict

Level = Literal["low", "high"]


class Tag(TypedDict):
    name: str
    level: Level


class Row(TypedDict):
    id: int
    tag: NotRequired[Tag]


def touch(row: Row) -> Row:
    row["id"] += 1
    return row


def fresh(name: str) -> Row:
    return {"tag": {"level": "low", "name": name}, "id": 0}
