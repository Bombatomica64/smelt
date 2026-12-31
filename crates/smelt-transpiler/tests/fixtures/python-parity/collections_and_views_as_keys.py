from collections import Counter, OrderedDict, defaultdict, deque
from collections.abc import KeysView, ValuesView


def views() -> None:
    d = {"a": 1}
    e = {"b": 2}
    values = d.values()
    seen: set[tuple[int, ValuesView[int]]] = {(1, values)}
    print((1, values) in seen, (1, d.values()) in seen, (1, e.values()) in seen)
    try:
        keys: set[tuple[int, KeysView[str]]] = {(1, d.keys())}
        print(len(keys))
    except TypeError as error:
        print(error)
    try:
        table: dict[KeysView[str] | str, int] = {}
        table["x"] = 1
        table[d.keys()] = 2
        print(len(table))
    except TypeError as error:
        print(error)


def collections() -> None:
    try:
        a: set[tuple[int, deque[int]]] = {(1, deque([1]))}
        print(len(a))
    except TypeError as error:
        print(error)
    try:
        b: dict[Counter[str] | str, int] = {"x": 1}
        b[Counter("ab")] = 2
        print(len(b))
    except TypeError as error:
        print(error)
    c: set[tuple[int, defaultdict[str, int]]] = set()
    d: dict[tuple[OrderedDict[str, int], int], int] = {}
    try:
        c.add((1, defaultdict(int)))
        print(len(c))
    except TypeError as error:
        print(error)
    empty: OrderedDict[str, int] = OrderedDict()
    try:
        print(d.get((empty, 1)))
    except TypeError as error:
        print(error)


views()
collections()
