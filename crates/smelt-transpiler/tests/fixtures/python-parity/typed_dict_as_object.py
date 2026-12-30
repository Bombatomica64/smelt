"""A `TypedDict` held as `object`, as `Any` and read from JSON."""

import json
from typing import Any, NotRequired, TypedDict


class Inner(TypedDict):
    n: int


class Row(TypedDict):
    id: int
    inner: Inner
    tags: NotRequired[list[str]]
    none: NotRequired[int | None]


def walk(value: object, depth: int = 0) -> None:
    pad = "  " * depth
    if isinstance(value, dict):
        for k in value:
            print(pad, k)
            walk(value[k], depth + 1)
    elif isinstance(value, list):
        for item in value:
            walk(item, depth + 1)
    else:
        print(pad, repr(value))


r: Row = {"tags": ["a"], "id": 1, "inner": {"n": 2}}
walk(r)
a: Any = r
print(a.pop("tags"), r, len(a), "id" in a, bool(a))
a.setdefault("tags", []).append("q")
a["none"] = None
print(r, r.get("none", 5), "none" in r)
a.update({"id": 9}, tags=["u"])
print(r["id"], r["tags"], a.get("zz", 1), list(a.items()))
del a["tags"]
print(r, a is r, a == {"id": 9, "inner": {"n": 2}, "none": None}, r == a)
a["other"] = 4
print(r, len(r), list(r))
c = a.copy()
c["id"] = 10
print(r["id"], c, type(a).__name__, type(r).__name__)
a |= {"id": 11}
print(r["id"], str(a), f"{a}", sorted(a))
inner: Inner = a["inner"]
inner["n"] = 99
print(r["inner"]["n"])
try:
    print(a["missing"])
except KeyError as e:
    print("KeyError", e)
values: list[object] = [r, 1, "x"]
print(values, [isinstance(v, dict) for v in values])


loaded: Row = json.loads('{"inner": {"n": 3}, "id": 7, "extra": [1, 2]}')
print(loaded, loaded["inner"]["n"], len(loaded), json.dumps(loaded), json.dumps(r))
back: Row = a
back["id"] = 77
print(r["id"])
