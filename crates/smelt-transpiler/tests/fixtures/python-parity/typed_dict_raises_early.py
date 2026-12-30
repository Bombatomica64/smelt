"""Where a dictionary that does not fit a `TypedDict` raises, and what it holds after."""

import json
from typing import Any, TypedDict


class Row(TypedDict):
    id: int
    name: str


class Other(TypedDict):
    id: int


def read(text: str) -> None:
    try:
        row: Row = json.loads(text)
        print("read", len(row))
    except (KeyError, TypeError) as error:
        print(type(error).__name__, error)


read('{"id": 1}')
read('{"id": "1", "name": "n"}')


def change(value: Any, act: str) -> None:
    row: Row = value
    held: dict[str, Any] = value
    try:
        if act == "store":
            value["id"] = "text"
        elif act == "delete":
            del held["id"]
        elif act == "clear":
            value.clear()
        elif act == "other":
            other: Other = value
            other["id"] = 7
        print(act, "went on", held)
    except TypeError as error:
        print(act, "TypeError", error, row["id"], held)


for act in ["store", "delete", "clear", "other"]:
    change(json.loads('{"id": 1, "name": "n"}'), act)
