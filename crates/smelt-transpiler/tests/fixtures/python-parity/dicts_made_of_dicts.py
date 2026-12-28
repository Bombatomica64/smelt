"""`{**a, **b}`, `a | b` and `a |= b`."""

from collections import Counter, OrderedDict
from dataclasses import dataclass, field
from typing import Any

DEFAULTS = {"port": 80, "retries": 3}
LIMITS = {**DEFAULTS, "retries": 5}


def merged(first: dict[str, int], second: dict[str, int]) -> dict[str, int]:
    return {**first, **second}


def labelled(first: dict[str, int]) -> dict[str, int | str]:
    return {**first, "name": "x"}


def seen(text: str) -> dict[str, int]:
    print("read", text)
    return {text: len(text)}


@dataclass
class Config:
    values: dict[str, int] = field(default_factory=dict)

    def having(self, more: dict[str, int]) -> "Config":
        return Config({**self.values, **more})


one = {"a": 1, "b": 2}
two = {"b": 20, "c": 30}
print(merged(one, two), one, two)
print(labelled(one))
copy = {**one}
copy["z"] = 9
print(copy, one)
print({"b": 0, **one, "a": 7}, {**one, "q": 1}, {**one})
print({**seen("one"), "x": 0, **seen("three")})
print(one | two, two | one, one | {"s": "text"})
one |= two
print(one)
other = one
other |= {"new": 5}
print(one is other, one)
print(Config({"k": 1}).having({"j": 2, "k": 3}).values, LIMITS)
print({**Counter("abca"), "n": 0}, {**OrderedDict({"x": 1})})
mixed = {1: "a", "two": 2.5}
print(mixed)
lists: dict[str, list[int]] = {"a": [1], "b": []}
lists["b"].append(4)
print(lists, {**lists, "c": []})
value: Any = {"p": 1}
print({**value, "q": 2}, {"o": 0, **value} | {"p": 5}, value)
named: dict[str, int] = {**value, "r": 3}
named["r"] += 1
print(named)
joined = value | {"s": 4}
counts: dict[str, int] = joined
counts["t"] = 5
print(joined, counts, value)


class Table:
    def __init__(self) -> None:
        self.rows = {"a": 1}

    def add(self, more: dict[str, int]) -> None:
        self.rows |= more
        self.rows = self.rows | {"last": 0}


table = Table()
table.add({"b": 2})
print(table.rows)


class Rows:
    def __init__(self) -> None:
        self.rows = {"a": 1}

    def add(self, more: dict[str, int]) -> None:
        self.rows.update(more)
        self.rows.update(self.rows)
        self.rows |= {"z": 9}
        self.rows |= self.rows


held = Rows()
seen_rows = held.rows
held.add({"b": 2})
held.rows.update({"q": 5})
groups = {"one": {"x": 1}}
groups["one"].update({"y": 2})
groups["one"] |= {"w": 3}
print(held.rows, seen_rows is held.rows, groups)
