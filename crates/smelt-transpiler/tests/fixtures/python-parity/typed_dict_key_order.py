"""The order of the keys of a `TypedDict` that gets its optional keys one by one."""

import json
from typing import Any, NotRequired, TypedDict


class Row(TypedDict, total=False):
    a: str
    b: int
    c: str | None
    d: int


class Base(TypedDict):
    id: int
    note: NotRequired[str]


class Derived(Base):
    extra: int


class Middle(TypedDict):
    first: int
    maybe: NotRequired[int]
    last: int


class Empty(TypedDict):
    pass


def show(row: Row) -> None:
    plain: dict[str, object] = dict(row)
    print(row, list(row), plain, json.dumps(row), len(row))


in_order: Row = {}
in_order["a"] = "x"
in_order["b"] = 1
in_order["c"] = None
in_order["d"] = 2
show(in_order)

backwards: Row = {}
backwards["d"] = 1
backwards["c"] = None
backwards["b"] = 2
backwards["a"] = "y"
show(backwards)

gap: Row = {"a": "x", "d": 4}
gap["b"] = 2
show(gap)
gap["c"] = "z"
show(gap)

again: Row = {"a": "x", "b": 1, "c": "z"}
del again["b"]
show(again)
again["b"] = 3
show(again)
again["b"] = 4
show(again)

last: Row = {"a": "x", "b": 1}
del last["b"]
last["b"] = 5
last["d"] = 6
show(last)

base: Base = {"id": 1}
base["note"] = "n"
print(base, list(base))


def annotate(row: Base) -> None:
    row["note"] = "later"


derived: Derived = {"id": 1, "extra": 2}
annotate(derived)
print(derived, list(derived))
own: Derived = {"id": 1, "extra": 2}
own["note"] = "own"
print(own, list(own))

middle: Middle = {"first": 1, "last": 3}
middle["maybe"] = 2
print(middle, list(middle))

raw: Any = json.loads('{"id": 1, "more": [1]}')
read: Base = raw
read["note"] = "end"
print(read, raw, json.dumps(raw))
nothing: Empty = {}
print(nothing, list(nothing))
