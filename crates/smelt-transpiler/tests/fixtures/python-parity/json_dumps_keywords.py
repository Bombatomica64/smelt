"""The keywords of `json.dumps`, each on its own and together."""

import enum
import json
from pathlib import Path
from typing import Any


class Color(str, enum.Enum):
    RED = "red"


class Point:
    def __init__(self, x: int, y: int) -> None:
        self.x = x
        self.y = y


class Loop:
    pass


def noted(name: str, value: int) -> int:
    print("asked", name)
    return value


def flag(name: str) -> bool:
    print("asked", name)
    return True


def plain(value: Any) -> Any:
    print("default for", type(value).__name__)
    if isinstance(value, Point):
        return {"x": value.x, "y": value.y}
    if isinstance(value, set):
        return sorted(value)
    if isinstance(value, Loop):
        return [value]
    raise TypeError(f"no form for {type(value).__name__}")


def shown(value: Any) -> str:
    try:
        return json.dumps(value, default=plain)
    except (TypeError, ValueError) as error:
        return f"{type(error).__name__}: {error}"


def finite(value: Any, indent: int) -> str:
    try:
        return json.dumps(value, allow_nan=False, indent=indent)
    except ValueError as error:
        return f"ValueError: {error}"


row = {"b": [1, 2.5], "a": {"deep": [], "none": None}}

# The keywords run in the order they are written.
print(json.dumps(row, sort_keys=flag("sort_keys"), indent=noted("indent", 2)))
print(json.dumps(row, indent=noted("indent", 1), ensure_ascii=flag("ensure_ascii"), sort_keys=flag("sort_keys")))

# `separators`, alone and with `indent`.
print(json.dumps(row, separators=(",", ":")))
print(json.dumps(row, separators=(" ,", " : "), indent=1))
print(json.dumps(row, indent="\t", separators=(",", "=")))
print(json.dumps(row, separators=None))
pair = (";", "->")
print(json.dumps((1, "two", [3]), separators=pair))

# An `indent` of nothing breaks lines too, and an empty container stays whole.
print(json.dumps([[], {}, [1]], indent=0))
print(json.dumps({"text": '[1, {"a": 2}]'}, indent=""))

# `allow_nan`.
print(json.dumps([float("nan"), float("-inf")]), json.dumps([1.5], allow_nan=False))
print(finite([1.0, float("nan")], 0))
print(finite({float("inf"): 1}, 2))
numbers: list[float] = [1.0, float("-inf")]
try:
    print(json.dumps(numbers, allow_nan=False))
except ValueError as error:
    print("ValueError:", error)

# `skipkeys`.
mixed: dict[Any, Any] = {"a": 1, (1, 2): 2, 3: {(4,): 5}, None: 6, Color.RED: 7}
print(json.dumps(mixed, skipkeys=True))
print(json.dumps(mixed, skipkeys=True, indent=2))
try:
    print(json.dumps(mixed))
except TypeError as error:
    print("TypeError:", error)
print(json.dumps({Color.RED: Color.RED}))

# `default`.
print(shown({"at": Point(1, 2), "set": {3, 1}, "n": 4}))
print(shown([b"raw", Point(1, 2)]))
print(shown(Loop()))
print(shown({"fine": [1, None, True]}))
print(json.dumps({"at": Point(3, 4)}, default=lambda value: value.x, indent=1))
print(json.dumps([{5}, 1], default=str))
print(json.dumps([1, 2], default=plain))
print(json.dumps({"when": (5, 6), "tag": {"t"}}, default=repr, sort_keys=True))
print(json.dumps([Path("a") / "b"], default=str))
