from collections import Counter
from collections.abc import Callable, Iterable, Iterator, KeysView, ValuesView
from typing import Any


class Item:
    def __init__(self, n: int) -> None:
        self.n = n

    def __repr__(self) -> str:
        return f"Item({self.n})"

    def __eq__(self, other: object) -> bool:
        return isinstance(other, Item) and other.n == self.n


def longest(groups: Iterable[Iterable[str]]) -> int:
    return max(len(list(g)) for g in groups)


def apply[T](f: Callable[[KeysView[str]], T], d: dict[str, int]) -> T:
    return f(d.keys())


def walk(values: ValuesView[Item]) -> Iterator[int]:
    for v in values:
        yield v.n


def pairs(d: dict[str, list[int]]) -> list[tuple[str, int]]:
    items = d.items()
    return [(k, n) for k, ns in items for n in ns]


def kind(value: Any) -> str:
    if isinstance(value, dict):
        return "dict"
    if isinstance(value, list):
        return "list"
    return type(value).__name__


def main() -> None:
    d = {"a": Item(1), "b": Item(2)}
    vs = d.values()
    print(vs, Item(2) in vs, Item(3) in vs, list(walk(vs)))
    d["a"].n = 9
    print(vs, sum(v.n for v in vs), max(vs, key=lambda v: v.n))
    print(
        longest([d.keys(), {"x": 1, "y": 2, "z": 3}.keys()]),
        apply(len, {"q": 1}),
        apply(lambda ks: list(ks), {"q": 1}),
    )
    print(pairs({"a": [1, 2], "b": [3]}), kind(d.keys()), kind([1]), kind({1: 2}))
    a, b = {"a": 1}, {"a": 1}
    ak, bk = a.keys(), b.keys()
    print(
        ak == bk,
        ak is bk,
        ak != bk,
        not ak == bk,
        a.items() == b.items(),
        a.values() == b.values(),
    )
    print(
        ak & bk == {"a"},
        ak | ["z"] == {"a", "z"},
        {"a", "k"} - ak,
        {"a"} == ak,
        {"a"} <= ak,
    )
    print(
        sorted(["z"] | ak),
        sorted(ak ^ ("a", "b")),
        a.items() - [("a", 1)],
        ak & "abc",
        {"y": 0} | ak == {"y", "a"},
    )
    b["n"] = 2
    print(ak < bk, ak <= bk, bk > ak, ak >= bk, len(bk) - len(ak))
    c = Counter("abca")
    top = c.values()
    c.update("zz")
    print(
        sorted(top),
        c.keys() & {"a"},
        c.keys() == {"a", "b", "c", "z"},
        c.items() == Counter("abcazz").items(),
    )
    copy = dict(a.items())
    copy["q"] = 1
    print(a, copy, dict([("k", 1)]), {**copy}.keys() - ak)
    s = "%s and %r" % (ak, a.values())
    print(s, "{}".format(a.items()), f"{ak!r:>20}")
    e: dict[str, int] = {}
    ek = e.keys()
    print("yes" if ek else "no", ek or "empty", [*ek], bool(e.items()))
    e["x"] = 1
    print("yes" if ek else "no", ek)
    if (found := e.keys()) and "x" in found:
        print("found", found)
    nested = {"k": {"in": 1}}
    for name, inner in nested.items():
        inner_keys = inner.keys()
        inner["more"] = 2
        print(name, inner_keys)


main()
