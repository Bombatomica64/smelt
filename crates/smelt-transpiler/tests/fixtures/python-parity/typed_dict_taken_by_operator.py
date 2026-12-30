"""An operator of a class, used through `Any`, takes a dictionary as a `TypedDict`.

No function of the program has a parameter of type `Any`.
"""

import json
from typing import Any, TypedDict


class Row(TypedDict):
    id: int


class Keeper:
    def __add__(self, row: Row) -> int:
        row["id"] += 1
        return row["id"]


held: dict[str, Any] = {"keeper": Keeper(), "value": json.loads('{"id": 1}')}
print(held["keeper"] + held["value"], held["value"])
