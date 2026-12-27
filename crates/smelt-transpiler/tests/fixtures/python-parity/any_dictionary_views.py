from collections import Counter, OrderedDict, defaultdict
from typing import Any


def shown(a: Any) -> None:
    keys, values, items = a.keys(), a.values(), a.items()
    a["z"] = 26
    print(keys, values, items)
    print(len(keys), len(values), len(items), bool(keys))
    print("z" in keys, 26 in values, ("z", 26) in items, "y" in keys)
    del a["a"]
    print(list(keys), sorted(values), [name for name, _ in items])
    print(type(keys).__name__, type(values).__name__, type(items).__name__)
    a.clear()
    print(keys, len(values), bool(items))


def compared(a: Any, b: Any) -> None:
    keys, values, items = a.keys(), a.values(), a.items()
    print(keys == {"a", "b"}, {"a", "b"} == keys, keys == ["a", "b"], keys == b.keys())
    print(
        items == {("a", 1), ("b", 2)},
        items == b.items(),
        values == b.values(),
        values == a.values(),
    )
    same: Any = values
    print(values == same, keys == a.keys(), keys is a.keys(), keys != b.keys())
    print(keys < {"a", "b", "c"}, keys >= b.keys(), items <= b.items())
    print(sorted(keys - {"a"}), sorted({"a", "x"} - keys), keys.isdisjoint(["q"]))
    print(isinstance(keys, set), isinstance(values, set), isinstance(items, set))
    print(isinstance(keys, list), isinstance(keys, dict), isinstance(items, tuple))
    try:
        print(values < b.values())
    except TypeError as error:
        print("TypeError", error)
    try:
        print(keys[0])
    except TypeError as error:
        print("TypeError", error)
    try:
        print(values.isdisjoint([]))
    except AttributeError as error:
        print("AttributeError", error)


def walked(a: Any) -> None:
    for value in a.values():
        a["b"] = 20
        print(value)
    for name, value in a.items():
        a["b"] = value + 1
        print(name, value)
    names = a.keys()
    try:
        for name in names:
            a[name + "!"] = 0
    except RuntimeError as error:
        print("RuntimeError", error)
    try:
        for value in a.values():
            a.popitem()
    except RuntimeError as error:
        print("RuntimeError", error)


def widened(numbers: dict[str, int]) -> None:
    a: Any = numbers
    values = a.values()
    a["text"] = "s"
    print(values, len(values))


shown({"a": 1, "b": 2})
shown(OrderedDict({"a": 1}))
shown(Counter({"a": 4}))
shown(defaultdict(int, {"a": 4}))
compared({"a": 1, "b": 2}, {"b": 3, "a": 1})
walked({"a": 1, "b": 2})
widened({"n": 1})
