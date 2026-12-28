"""The keys and the items of a dictionary are sets where they are compared or combined."""

from collections import Counter, OrderedDict, defaultdict


def views_and_searches() -> None:
    k: dict[int, int] = {1: 1, 2: 2}
    m: dict[int, int] = {2: 2, 1: 1}
    print(k.keys() == m.keys(), k.keys() == {1, 2}, k.items() == m.items())
    p: dict[int | str, int] = {1: 1, "a": 2}
    q: dict[int | str, int] = {"a": 2, 1: 1}
    print(p.keys() == q.keys(), p.items() == q.items(), {1, "a"} == p.keys())
    f: list[int | list[int]] = [1, [2]]
    print(f == [1, [2]], [2] in f, f.index([2]), f.count([2]))
    f.remove([2])
    print(f, (1, "a") == (1, "a"))


def combined_views() -> None:
    k: dict[int, int] = {1: 1, 2: 2}
    m: dict[int, int] = {2: 2, 3: 1}
    print(
        sorted(k.keys() & m.keys()),
        sorted(k.keys() - m.keys()),
        len(k.keys() | m.keys()),
    )
    print(k.keys() <= {1, 2, 3}, k.items() & m.items())


def views_of_mappings() -> None:
    c = Counter("aab")
    d = Counter("bcc")
    print(
        c.keys() == d.keys(),
        sorted(c.keys() & d.keys()),
        c.items() == Counter("baa").items(),
    )
    o: OrderedDict[str, list[int]] = OrderedDict()
    o["x"] = [1]
    o["y"] = [2]
    e: dict[str, list[int]] = {"y": [2], "x": [1]}
    f: dict[str, list[int]] = {"x": [1], "y": [2]}
    print(
        e.items() == f.items(),
        o.keys() == e.keys(),
        e.keys() != f.keys(),
        e.keys() < {"x", "y", "z"},
    )
    print(
        list(e.keys()) == list(f.keys()),
        {"x", "y"} >= e.keys() >= {"x"},
        e.keys() ^ {"x"},
    )
    print({"x", "y"} == e.keys(), e.keys() == ["y", "x"])


class Box:
    def __init__(self) -> None:
        self.parts: dict[str, list[int]] = {}

    def keys(self) -> list[str]:
        return ["b", "a"]


def views_with_values_that_have_no_hash() -> None:
    d: defaultdict[str, list[int]] = defaultdict(list)
    e: defaultdict[str, list[int]] = defaultdict(list)
    d["a"].append(1)
    d["b"].append(2)
    e["b"].append(2)
    e["a"].append(1)
    print(d.items() == e.items(), d.keys() == e.keys(), d.items() != e.items())
    box = Box()
    print(box.keys() == ["b", "a"], box.keys() == ["a", "b"])
    f: dict[str, float] = {"x": 1.5, "y": 2.0}
    g: dict[str, float] = {"y": 2.0, "x": 1.0}
    print(f.items() & g.items(), f.items() == g.items(), f.items() >= {("x", 1.5)})
    p: dict[str, int] = {"x": 1}
    q: dict[str, float] = {"x": 1.0}
    print(p.items() == q.items(), p.keys() == q.keys())
    n: dict[int, int] = {1: 1}
    print(n.keys() == p.keys(), n.keys() == {1.0})


views_and_searches()
combined_views()
views_of_mappings()
views_with_values_that_have_no_hash()
