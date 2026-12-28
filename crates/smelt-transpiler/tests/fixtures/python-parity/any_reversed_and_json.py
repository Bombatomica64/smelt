"""`reversed`, `json` and copies of values of no static type."""

import json
from typing import Any


def pick(name: str) -> Any:
    table: dict[str, Any] = {
        "list": [3, 1, 2],
        "text": "abc",
        "tuple": (1, "x"),
        "int": 7,
        "dict": {"b": 1, "a": 2},
    }
    return table[name]


for name in ("list", "text", "tuple", "dict", "int"):
    value = pick(name)
    try:
        print(list(reversed(value)))
        for item in reversed(value):
            print(item, end=" ")
        print()
    except TypeError as error:
        print(error)
loaded = json.loads('{"a": [1, 2.5, null, true, "x"], "b": {"c": -3}}')
print(loaded, type(loaded).__name__, loaded["a"][1], loaded["b"]["c"] + 1)
data: Any = json.loads("[1, 2]")
data.append(3)
print(data, json.dumps(data), len(data))
print(sorted(pick("list"), key=lambda x: -x), sorted(pick("list"), reverse=True))
print(tuple(pick("list")), {**pick("dict")}, pick("dict") | {"c": 3})
print(json.dumps(pick("dict")), json.dumps(loaded, indent=1))
