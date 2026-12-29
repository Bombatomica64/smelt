"""What a dictionary read as a `TypedDict` raises inside a `try`."""

import json
from typing import Any, TypedDict


def loosely(value: Any) -> Any:
    return value


class Inner(TypedDict):
    n: int


class Row(TypedDict):
    id: int
    name: str


class Outer(TypedDict):
    row: Row
    inner: list[Inner]


class Cat(TypedDict):
    lives: int


class Dog(TypedDict):
    tricks: list[str]


def missing(text: str) -> None:
    try:
        row: Row = json.loads(text)
        print(row["id"], row["name"])
    except KeyError as error:
        print("missing", error, error.args)


missing('{"id": 1, "name": "a"}')
missing('{"name": "a"}')
missing('{"id": 1}')


def missing_inside(text: str) -> None:
    try:
        outer: Outer = json.loads(text)
        print(outer["row"]["name"], [inner["n"] for inner in outer["inner"]])
    except KeyError as error:
        print("missing inside", error)


missing_inside('{"row": {"id": 1, "name": "b"}, "inner": [{"n": 1}, {"n": 2}]}')
missing_inside('{"row": {"id": 1}, "inner": []}')
missing_inside('{"row": {"id": 1, "name": "b"}, "inner": [{"n": 1}, {}]}')
missing_inside('{"row": {"id": 1, "name": "b"}}')


def missing_items(text: str) -> None:
    try:
        rows: list[Row] = json.loads(text)
        print([row["name"] for row in rows])
        named: dict[str, Row] = json.loads('{"a": ' + text[1:-1] + "}")
        print(named["a"]["name"])
    except KeyError as error:
        print("missing item", error)


missing_items('[{"id": 1, "name": "c"}]')
missing_items('[{"id": 1}]')


def missing_member(text: str) -> None:
    try:
        animal: Cat | Dog = json.loads(text)
        print("lives" in animal, animal["lives"] if "lives" in animal else animal["tricks"])
    except KeyError as error:
        print("missing member", isinstance(error, KeyError))


missing_member('{"lives": 9}')
missing_member('{"tricks": ["sit"]}')
missing_member("{}")


def unwritten(text: str) -> None:
    try:
        row: Row = json.loads(text)
        print(row["id"] + 1)
    except TypeError:
        print("another type")


unwritten('{"id": "1", "name": "a"}')
unwritten("[]")
unwritten("null")


def store(value: Any, act: str) -> None:
    row: Row = value
    held: dict[str, Any] = value
    try:
        if act == "any":
            value["id"] = "text"
        elif act == "dict":
            held["id"] = "text"
        elif act == "list":
            held["id"] = [1]
        elif act == "update":
            held.update({"id": None})
        elif act == "or":
            held |= {"id": None}
        print(row["id"] + 1)
    except TypeError:
        print(act, "TypeError")


for act in ["any", "dict", "list", "update", "or", "nothing"]:
    store(json.loads('{"id": 1, "name": "n"}'), act)


def remove(value: Any, act: str) -> None:
    row: Row = value
    held: dict[str, Any] = value
    try:
        if act == "any":
            del value["id"]
        elif act == "dict":
            del held["id"]
        elif act == "pop":
            held.pop("id")
        elif act == "clear any":
            value.clear()
        elif act == "clear dict":
            held.clear()
        print(row["id"])
    except (KeyError, TypeError):
        print(act, "removed")


for act in ["any", "dict", "pop", "clear any", "clear dict", "nothing"]:
    remove(json.loads('{"id": 1, "name": "n"}'), act)

shared: dict[str, Any] = loosely({"id": 1, "name": "s"})
kept: Row = loosely(shared)


def store_global() -> None:
    try:
        shared["id"] = "text"
        print(kept["id"] + 1)
    except TypeError:
        print("global TypeError")


store_global()
