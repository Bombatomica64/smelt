from collections import Counter, OrderedDict, defaultdict
from collections.abc import ItemsView, KeysView, ValuesView


def sizes(
    keys: KeysView[str], values: ValuesView[int], items: ItemsView[str, int]
) -> tuple[int, int, int]:
    return len(keys), len(values), len(items)


def names(table: dict[str, int]) -> KeysView[str]:
    return table.keys()


class Registry:
    def __init__(self) -> None:
        self.table: dict[str, int] = {}
        self.keys = self.table.keys()
        self.values: ValuesView[int] = self.table.values()

    def put(self, name: str, value: int) -> None:
        self.table[name] = value


def held() -> None:
    d = {"a": 1}
    ks = d.keys()
    vs = d.values()
    its = d.items()
    print(ks, vs, its)
    d["b"] = 2
    print("b" in ks, "c" in ks, "c" not in ks, len(ks), [k for k in ks])
    print(2 in vs, ("b", 2) in its, ("b", 3) in its, sum(vs), sorted(vs, reverse=True))
    for k, v in its:
        print(k, v)
    del d["a"]
    print(list(ks), list(vs), list(its), bool(ks))
    d.clear()
    print(list(ks), bool(ks), not vs, ks, vs, its)


def passed() -> None:
    d = {"a": 1, "b": 2}
    print(sizes(d.keys(), d.values(), d.items()))
    got = names(d)
    d["c"] = 3
    print(
        got, len(got), max(got), "-".join(got), tuple(got), set(got) == {"a", "b", "c"}
    )
    registry = Registry()
    registry.put("x", 1)
    registry.put("y", 2)
    print(registry.keys, registry.values, sum(registry.values))


def compared() -> None:
    d = {"a": 1, "b": 2}
    e = {"b": 2, "a": 1}
    ks = d.keys()
    vs = d.values()
    its = d.items()
    print(
        ks == e.keys(), ks == {"a", "b"}, ks != {"a"}, ks <= {"a", "b", "c"}, ks > {"a"}
    )
    print(
        its == e.items(),
        its == {("a", 1), ("b", 2)},
        vs == vs,
        vs == d.values(),
        vs != e.values(),
    )
    print(ks is ks, ks is d.keys(), vs is not vs, ks == ["a", "b"])
    print(
        sorted(ks & {"a", "z"}),
        sorted(ks | {"z"}),
        sorted(ks - {"a"}),
        sorted(ks ^ {"a", "z"}),
    )
    print(
        sorted(its & {("a", 1), ("a", 2)}),
        ks.isdisjoint({"z"}),
        d.keys().isdisjoint(e.keys()),
    )
    unhashable = {"a": [1]}
    items = unhashable.items()
    print(items == {"a": [1]}.items(), items == {"a": [2]}.items(), items)


def of_collections() -> None:
    counts = Counter("aab")
    ck = counts.keys()
    counts["z"] = 5
    print(ck, counts.values(), "z" in ck, "q" in ck)
    groups: defaultdict[str, list[int]] = defaultdict(list)
    gi = groups.items()
    groups["n"].append(1)
    print(gi, len(gi))
    ordered = OrderedDict([("k", 1.5)])
    ok = ordered.keys()
    ordered["l"] = 2.0
    print(ok, ordered.values(), ordered.items(), type(ok).__name__, type(ck).__name__)


def changed() -> None:
    d = {"a": 1}
    ks = d.keys()
    try:
        for k in ks:
            d[k + "x"] = 2
    except RuntimeError as error:
        print("RuntimeError", error)
    its = d.items()
    try:
        for _, v in its:
            d[str(v)] = v
    except RuntimeError as error:
        print("RuntimeError", error)
    print(ks)


def stored() -> None:
    a = {"x": 1}
    b = {"y": 2}
    both = [a.keys(), b.keys()]
    a["z"] = 3
    print(both, [len(ks) for ks in both])
    by_name = {"a": a.values(), "b": b.values()}
    a["w"] = 4
    print(by_name)
    chosen = a.keys() if len(a) > 1 else b.keys()
    a["last"] = 5
    print(chosen, f"{chosen} {len(chosen)}", str(chosen), repr(chosen))
    print({1: "one"}.keys(), {(1, 2): None}.items())


held()
passed()
compared()
of_collections()
changed()
stored()
