"""A function given as one of `Any` takes a dictionary as a `TypedDict`."""

from collections.abc import Callable
from typing import Any, TypedDict


class Row(TypedDict):
    id: int


def bump(row: Row) -> None:
    row["id"] += 1


def run(act: Callable[[Any], None], value: Any) -> None:
    act(value)
    print(value)


run(bump, {"id": 1})
