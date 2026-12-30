"""A dictionary and the `TypedDict` read from it are one object."""

import json
from collections.abc import Mapping
from typing import Any, NotRequired, TypedDict


class Inner(TypedDict):
    n: int


class Row(TypedDict):
    id: int
    name: NotRequired[str]
    inner: NotRequired[Inner]
    tags: NotRequired[list[str]]


def loosely(value: Any) -> Any:
    return value


raw: Any = json.loads('{"id": 1, "extra": [1]}')
row: Row = raw
row["id"] = 2
print(raw["id"], raw, row is raw, raw is row)
raw["id"] = 3
raw["name"] = "n"
print(row["id"], row.get("name"), row, len(row))
del raw["name"]
print("name" in row, "name" in raw, list(raw), raw == row, row == raw)
again: Row = raw
again["id"] = 4
print(row["id"], raw["id"], again is row)

nested: Any = loosely({"id": 1, "inner": {"n": 1}, "tags": ["a"]})
whole: Row = nested
whole["inner"]["n"] = 5
whole["tags"].append("b")
print(nested)
nested["inner"]["n"] = 6
nested["tags"].append("c")
print(whole, whole["inner"]["n"])

many: Any = loosely([{"id": 1}, {"id": 2}])
rows: list[Row] = many
rows[0]["id"] = 10
many[1]["id"] = 20
print(many, rows, [r["id"] for r in rows])
rows.append({"id": 30})
many[2]["id"] = 31
print(rows[2], len(many))

named: Any = loosely({"a": {"id": 1}})
table: dict[str, Row] = named
table["a"]["id"] = 7
named["a"]["name"] = "seven"
print(named, table)

typed: dict[str, int] = {"id": 1}
loose: Any = loosely(typed)
seen: Row = loose
seen["id"] = 8
print(typed["id"], typed, loose)
typed["id"] = 9
print(seen["id"], sum(typed.values()), "id" in typed, len(typed))
typed["id"] += 1
for key, value in typed.items():
    print(key, value)
print(seen, typed.get("id"), typed == {"id": 10})


def show(values: Mapping[str, object], source: Row) -> None:
    source["id"] = 100
    source["name"] = "shown"
    print(values["id"], len(values), list(values), "name" in values, values)


show(row, row)


class Holder:
    def __init__(self, values: Mapping[str, object]) -> None:
        self.values = values


holder = Holder(row)
row["id"] = 101
print(holder.values["id"], holder.values.get("name"), dict(holder.values))

anything: Any = loosely(row)
plain: dict[str, Any] = anything
plain["id"] = 102
plain["more"] = 1
print(row, plain is anything, anything["more"])
row["id"] = 103
print(plain["id"], plain)
plain.update({"id": 104}, name="u")
print(row["id"], row.get("name"), plain.pop("more"), plain.setdefault("name", "z"), row)


def fail(text: str) -> None:
    value: Any = json.loads(text)
    try:
        read: Row = value
        print("read", read["id"])
    except KeyError as error:
        print("KeyError", error, error.args)


fail('{"name": "x"}')
fail('{"id": 5}')
fail('{"id": 1, "name": "x"}')
