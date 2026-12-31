"""A loop over a container of `collections` that the loop changes."""

from collections import Counter, OrderedDict, defaultdict, deque
from typing import Any


def subclasses() -> None:
    o: OrderedDict[str, int] = OrderedDict([("a", 1), ("b", 2)])
    d: defaultdict[str, int] = defaultdict(int)
    d["a"] = 1
    d["b"] = 2
    c = Counter("ab")
    try:
        for k in o.keys():
            print(k)
            o["c"] = 3
    except RuntimeError as e:
        print("o.keys", e)
    try:
        for v in o.values():
            print(v)
            del o["a"]
    except RuntimeError as e:
        print("o.values", e)
    try:
        for k in o:
            print(k)
            o["z"] = 3
    except RuntimeError as e:
        print("o", e)
    try:
        for k, v in o.items():
            print(k, v)
            o.move_to_end(k)
            if len(o) > 9:
                break
            o[k + "x"] = 1
    except RuntimeError as e:
        print("o.items", e)
    try:
        for k, v in d.items():
            print(k, v)
            d["q"] += v
    except RuntimeError as e:
        print("d.items", e)
    try:
        for k in d:
            print(k)
            d[k + "x"] = 1
    except RuntimeError as e:
        print("d", e)
    try:
        for v in c.values():
            print(v)
            c["zz"] += v
    except RuntimeError as e:
        print("c.values", e)
    try:
        for k in c:
            print(k)
            c[k + "x"] = 1
    except RuntimeError as e:
        print("c", e)
    for k in d.keys():
        d[k] = 7
    print(dict(d))
    try:
        for k in o:
            o.move_to_end(k)
    except RuntimeError as e:
        print("moved", e)
    w = o.keys()
    try:
        for k in w:
            o[k + "y"] = 1
    except RuntimeError as e:
        print("held", e)


def deques() -> None:
    q: deque[int] = deque([1, 2])
    try:
        for x in q:
            print(x)
            q.append(3)
    except RuntimeError as e:
        print(e)
    try:
        for x in q:
            q[0] = 9
            if x == 3:
                q.pop()
    except RuntimeError as e:
        print("last", e)
    print(q)
    i = iter(q)
    q.append(1)
    try:
        print(next(i))
    except RuntimeError as e:
        print("next", e)


def steps(size: int, change: str) -> None:
    o: OrderedDict[int, int] = OrderedDict([(i, i) for i in range(size)])
    seen: list[int] = []
    try:
        for k in o:
            seen.append(k)
            if change == "value":
                o[k] = 5
            elif change == "new":
                o[k + 10] = 5
            elif change == "clear":
                o.clear()
            elif change == "pop":
                o.pop(k)
            elif change == "move":
                o.move_to_end(k)
            elif change == "last":
                o.move_to_end(size - 1)
            elif change == "first":
                o.move_to_end(k, last=False)
            elif change == "popitem":
                o.popitem()
            elif change == "default":
                o.setdefault(k, 3)
        print(size, change, "ok", seen)
    except RuntimeError as e:
        print(size, change, e, seen)


def untyped(x: Any) -> None:
    seen: list[Any] = []
    try:
        for k in x:
            seen.append(k)
            x["new"] = 1
        print("ok", seen)
    except RuntimeError as e:
        print(e, seen)


def main() -> None:
    subclasses()
    deques()
    for size in (1, 2, 3):
        for change in "value new clear pop move last first popitem default".split():
            steps(size, change)
    untyped(OrderedDict([("a", 1)]))
    untyped(OrderedDict([("a", 1), ("b", 2)]))
    untyped(defaultdict(int, {"a": 1}))
    c = Counter("ab")
    lines = (f"{k}={n}" for k, n in c.items())
    c["b"] += 1
    print(next(lines), next(lines))
    c["c"] = 1
    try:
        print(next(lines))
    except RuntimeError as e:
        print(e)
    print([k for k in c], {v for v in c.values()}, [*deque("xy")])


main()
