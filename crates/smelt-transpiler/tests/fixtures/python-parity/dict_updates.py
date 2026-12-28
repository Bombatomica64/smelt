"""The dictionary methods that change one in place, at any place."""

import json
from typing import Any


class Table:
    def __init__(self) -> None:
        self.rows = {"a": 1, "b": 2, "c": 3}


LIMITS = {"x": 1}


def made(table: Table) -> dict[str, int]:
    print("made")
    return table.rows


def limited() -> None:
    LIMITS.update({"y": 2})
    print(LIMITS.pop("x"), LIMITS.setdefault("z", 5), LIMITS)


table = Table()
made(table).update({"d": 4})
print(made(table).pop("a"), made(table).setdefault("e", 6), table.rows)
print(table.rows.pop("zz", 0), table.rows.popitem(), table.rows)
del table.rows["b"]
groups = {"one": {"x": 1}, "two": {"y": 2}}
rows = [{"k": 1}]
rows[0].update({"m": 2})
print(groups["one"].pop("x"), groups["one"].setdefault("w", 7), rows, groups)
groups["two"].clear()
made(table).clear()
print(groups, table.rows)
limited()
LIMITS.clear()
print(LIMITS)


filled = Table()
filled.rows.update([("b", 2), ("c", 3)])
filled.rows.update(d=4, e=5)
filled.rows.update({"f": 6}, g=7)
filled.rows.update((name, len(name)) for name in ("hh", "iii"))
filled.rows.update(zip(["j", "k"], [1, 2]))
filled.rows.update()
print(filled.rows)


class Config:
    def __init__(self, values: dict[str, int]) -> None:
        self.values = values

    def having(self, found: dict[str, int]) -> "Config":
        self.values.update(found)
        return self


config = Config({"a": 1})
print(config.having({"b": 2}).values)
config.having({"b": 3}).values.update([("c", 4)])
print(config.values)


def seen(name: str) -> dict[str, int]:
    print("seen", name)
    return {name: len(name)}


def held() -> dict[str, int]:
    print("held")
    return config.values


held().update(seen("one"), two=seen("three")["three"])
print(config.values)
tables: list[dict[str, dict[str, int]]] = [{"x": {"a": 1}}]
tables[0]["x"].update(z=3)
tables[0]["x"] |= [("w", 4)]
print(tables)
shared: Any = config.values
shared.update({"t": "text"})
print(shared, len(config.values))
loaded: dict[str, Any] = {}
loaded.update(json.loads('{"k": [1, 2]}'))
print(loaded)
