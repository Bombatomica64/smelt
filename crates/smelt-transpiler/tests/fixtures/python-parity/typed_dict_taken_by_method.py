"""A method called through `Any` takes a dictionary as a `TypedDict`."""

from typing import Any, TypedDict


class Row(TypedDict):
    id: int


class Keeper:
    def take(self, row: Row) -> None:
        row["id"] += 1


def run(keeper: Any, value: Any) -> None:
    keeper.take(value)
    print(value)


run(Keeper(), {"id": 1})
