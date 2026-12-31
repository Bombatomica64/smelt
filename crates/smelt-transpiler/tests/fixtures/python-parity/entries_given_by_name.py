"""Entries that a mapping is given by name, of other types than those it has."""

from collections import Counter, OrderedDict, defaultdict
from collections.abc import Iterable


def updated() -> None:
    rows: dict[str, Iterable[int]] = {"a": {5}}
    rows.update(b=[3, 1, 3])
    rows.update({"c": (4, 4)}, d=range(2))
    for name, row in rows.items():
        print(name, row, sum(row))


def made() -> None:
    rows: dict[str, Iterable[int]] = dict(a=[3, 1, 3])
    rows["b"] = {2}
    print(rows)
    pairs: dict[str, Iterable[int]] = dict([("a", [1]), ("b", (2, 3))], c={4})
    print(pairs)
    print(dict([(1, "a"), (True, "b")]), dict([("n", [])], m=[1]))
    base = {"a": 1}
    copy = dict(base)
    copy["b"] = 2
    print(base, copy, dict(base, a=5), dict({"x": 1}))


def collections_made() -> None:
    rows: OrderedDict[str, Iterable[int]] = OrderedDict(a=[3, 1, 3])
    rows["b"] = {2}
    print(rows)
    kept: defaultdict[str, Iterable[int]] = defaultdict(list, a=(1, 2))
    kept["b"] = {2}
    print(kept["c"])
    print(kept)
    counts = Counter(red=4, blue=2)
    counts.update(red=1)
    print(counts, counts.most_common(1))
    numbers = defaultdict(int, z=4)
    numbers["q"] += 1
    print(numbers, OrderedDict([("k", 1)], z=3), OrderedDict(b=1, a=2))


written: dict[str, Iterable[int]] = {"a": [3, 1, 3]}
written["b"] = {2}
print(written)
updated()
made()
collections_made()
