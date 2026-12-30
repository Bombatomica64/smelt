"""A dictionary read as a `TypedDict` where it stands is still the same one.

No function of the program has a parameter of type `Any`.
"""

import json
from typing import Any, TypedDict


class Row(TypedDict):
    id: int


held: dict[str, Any] = {"value": json.loads('{"id": 1}')}
row: Row = held["value"]
row["id"] += 1
print(held["value"], row["id"])
