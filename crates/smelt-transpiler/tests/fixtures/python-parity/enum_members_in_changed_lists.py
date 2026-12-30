"""Slices, insertions and unpacked names."""

import json
from enum import StrEnum


class Color(StrEnum):
    RED = "red"


names: list[str] = [Color.RED, "a", Color.RED]
names[1:2] = ["p", Color.RED]
del names[0]
print(names, json.dumps(names))
other = names[:]
other.append("o")
print(names, other)
a, b = "x", 1
a = Color.RED
print([a], b)
rows: dict[str, list[str]] = {"n": names}
rows["n"].insert(0, Color.RED)
rows.update({"m": [Color.RED]})
print(rows, names)
for index, name in enumerate(names):
    names[index] = name if index else Color.RED
print(names, list(map(repr, names)), list(filter(None, names)))
