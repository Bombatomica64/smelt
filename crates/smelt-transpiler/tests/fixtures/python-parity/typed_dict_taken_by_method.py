"""A method called through `Any` takes a dictionary as a `TypedDict`.

No function of the program has a parameter of type `Any`.
"""

import json
from typing import Any, TypedDict


class Row(TypedDict):
    id: int


class Keeper:
    def take(self, row: Row) -> None:
        row["id"] += 1


held: dict[str, Any] = {"keeper": Keeper(), "value": json.loads('{"id": 1}')}
held["keeper"].take(held["value"])
print(held["value"])
