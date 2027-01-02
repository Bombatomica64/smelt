# `json.dumps` with sorted keys and with text as it is.
import json
from enum import IntEnum, StrEnum
from typing import Any


class Level(IntEnum):
    HIGH = 9
    LOW = 1


class Color(StrEnum):
    RED = "red"
    BLUE = "blue"


def untyped(value: Any) -> Any:
    return value


def shown(value: Any, sort: bool, ascii_only: bool) -> None:
    print(json.dumps(value, sort_keys=sort, ensure_ascii=ascii_only))


words: dict[str, int] = {"pear": 1, "Apple": 2, "äpple": 3, "apple": 4, "": 5}
print(json.dumps(words, sort_keys=True))
print(json.dumps(words, ensure_ascii=False))
print(json.dumps(words, sort_keys=True, ensure_ascii=False, indent=2))
print(json.dumps(words, sort_keys=False, ensure_ascii=True))
print(json.dumps({10: "a", 9: "b", -1: "c"}, sort_keys=True))
print(json.dumps({2.5: "a", -0.5: "b", float("inf"): "c"}, sort_keys=True))
print(json.dumps({True: 1, False: 0}, sort_keys=True))
print(json.dumps({Level.HIGH: 1, Level.LOW: 2}, sort_keys=True))
print(json.dumps({Color.RED: 1, Color.BLUE: 2}, sort_keys=True))
nested: dict[str, Any] = {"z": [{"b": 1, "a": None}, ("é", 2.0)], "a": {"y": True, "x": {}}}
print(json.dumps(nested, sort_keys=True))
print(json.dumps(nested, sort_keys=True, indent="\t"))
print(list(nested))
print(json.dumps("tab\t quote\" back\\ \x01 \x7f \u2028 😀", ensure_ascii=False))
print(json.dumps("tab\t quote\" back\\ \x01 \x7f \u2028 😀"))
for sort in (True, False):
    for ascii_only in (True, False):
        shown({"ö": 1, "b": "ü"}, sort, ascii_only)
mixed: dict[Any, Any] = {3: "a", 1.5: "b", True: "c"}
print(json.dumps(mixed, sort_keys=True))
for wrong in ({"a": 1, 2: 3}, {None: 1, "a": 2}, {"a": {1, 2}}, {"b": {1: 1, "c": 2}, "a": {3}}):
    try:
        print(json.dumps(untyped(wrong), sort_keys=True))
    except TypeError as error:
        print("TypeError", error)
print(json.dumps({None: 1}, sort_keys=True), json.dumps([], sort_keys=True))
