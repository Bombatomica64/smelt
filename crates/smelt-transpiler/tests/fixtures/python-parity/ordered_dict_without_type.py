from collections import OrderedDict
from typing import Any


def walk(a: Any, od: OrderedDict[str, int], key: str) -> None:
    try:
        for k in a:
            print(k)
            od.move_to_end(key)
    except RuntimeError as e:
        print(e)


def make() -> OrderedDict[str, int]:
    return OrderedDict([("a", 1), ("b", 2), ("c", 3)])


def main() -> None:
    od = make()
    walk(od, od, "a")
    od = make()
    walk(od, od, "c")
    od = make()
    walk(od.items(), od, "b")
    od = make()
    walk(od.values(), od, "c")
    a: Any = make()
    a.move_to_end("a")
    print(a)
    a.move_to_end("c", last=False)
    print(a, len(a), list(a), list(a.items()), "b" in a)
    try:
        a.move_to_end("zz")
    except KeyError as e:
        print("missing", e)
    for k in a:
        if k == "a":
            a["new"] = 5
    print(a, a.popitem(), a.pop("b"), a)
    try:
        for k in a.items():
            a.clear()
    except RuntimeError as e:
        print(e)
    print(a, len(a))
    try:
        a.popitem()
    except KeyError as e:
        print(e)
    a.update({"x": 1, "y": 2})
    i = iter(a)
    print(next(i), a.setdefault("x", 4), next(i))
    print(a.popitem(last=False), a.popitem(False), a)


main()
