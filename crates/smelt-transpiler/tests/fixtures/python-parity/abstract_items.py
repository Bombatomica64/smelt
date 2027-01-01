from collections import defaultdict, deque
from collections.abc import Iterable, Mapping, Sequence
from dataclasses import dataclass, field
from typing import Any


def items_of_one_type() -> None:
    d = {1: "a"}
    groups: list[Iterable[int]] = [d.keys(), {5: 1}.keys()]
    d[2] = "b"
    print(groups)


ones = [1]
by_kind: dict[str, Iterable[int]] = {"l": ones, "s": {2}, "t": (3,)}
ones.append(4)
print(by_kind, [sum(g) for g in by_kind.values()])


class Index:
    def __init__(self) -> None:
        self.groups: dict[str, Iterable[int]] = {}

    def put(self, name: str, items: Iterable[int]) -> None:
        self.groups[name] = items


def stored_items() -> None:
    index = Index()
    s = {2}
    index.put("s", s)
    s.add(3)
    index.put("t", (1, 2))
    index.put("l", [1])
    print(index.groups)


def appended_items() -> None:
    rows: list[Iterable[int]] = []
    s = {2}
    rows.append(s)
    s.add(3)
    rows.append((1, 2))
    print(rows)
    for row in rows:
        print(row, sum(row))


def listed(n: int) -> list[Sequence[int]]:
    return [[1], (2, 3)] if n else [(1,)]


def total(given: list[Sequence[int]]) -> int:
    return sum(len(row) for row in given)


def results_and_parameters() -> None:
    print(listed(0), listed(1), total(listed(1)), total([(1, 2)]))
    pairs: list[tuple[str, Iterable[int]]] = [("a", {1}), ("b", [2])]
    print(pairs)
    made: list[Sequence[int]] = [(i, i) for i in range(2)]
    print(made)


@dataclass
class Table:
    rows: list[Sequence[int]] = field(default_factory=list)
    by_name: dict[str, Mapping[str, int]] = field(default_factory=dict)


class Graph:
    def __init__(self, edges: dict[str, Iterable[str]]) -> None:
        self.edges = edges

    def next(self, name: str) -> Iterable[str]:
        return self.edges.get(name, ())

    def walk(self, start: str) -> list[str]:
        seen: list[str] = []
        waiting: deque[Iterable[str]] = deque([[start]])
        while waiting:
            for name in waiting.popleft():
                if name not in seen:
                    seen.append(name)
                    waiting.append(self.next(name))
        return seen


def widest(rows: list[Sequence[int]]) -> Sequence[int]:
    best: Sequence[int] = ()
    for row in rows:
        if len(row) > len(best):
            best = row
    return best


def walked_items() -> None:
    table = Table()
    table.rows.append([1])
    table.rows += [(1, 2, 3)]
    table.rows.extend([range(2)])
    table.by_name["d"] = {"a": 1}
    print(table, widest(table.rows))
    graph = Graph({"a": ["b", "c"], "b": {"d": 1}.keys(), "c": ("a",)})
    print(graph.walk("a"), graph.edges)
    shared = {"x"}
    graph.edges["d"] = shared
    shared.add("y")
    print(graph.next("d") is shared, graph.edges["d"] == shared, graph.next("zz"))
    kinds: defaultdict[str, Sequence[int]] = defaultdict(list)
    kinds["t"] = (1, 2)
    print(kinds["l"], kinds)
    pairs: list[tuple[str, Iterable[int]]] = [("a", {1}), ("b", [2])]
    for name, items in pairs:
        print(name, items, sum(items))
    optional: dict[str, Iterable[int] | None] = {"n": None, "s": {4}}
    print(optional, [sum(v) for v in optional.values() if v is not None])


class Extended:
    def __init__(self) -> None:
        self.rows: list[Sequence[int]] = []


def extended_items() -> None:
    table = Extended()
    table.rows.append([1])
    table.rows += [(1, 2, 3)]
    table.rows.extend([range(2)])
    print(table.rows)


def show_rows(rows: list[Sequence[int]]) -> None:
    print(rows)


def displays_as_arguments() -> None:
    named: list[Sequence[int]] = [[1], (1, 2)]
    show_rows(named)
    show_rows([(1, 2)])


def another_default() -> None:
    lists = {"a": [1]}
    print(lists.get("b", ()), lists.get("a", ()), len(lists.get("b", ())))
    for x in lists.get("a", ()):
        print(x)


class Nested:
    def __init__(self) -> None:
        self.parts: list[Sequence[object]] = []

    def wrap(self) -> None:
        self.parts.append(self.parts)
        self.parts = [self.parts]


def make(x: Any) -> list[Sequence[int]]:
    return x


def unknown_items() -> None:
    rows = make([[1]])
    rows += [[2]]
    rows.append([3])
    print(rows)
    nested = Nested()
    nested.parts.append([1])
    print(nested.parts)


class Tree:
    def __init__(self, kids: dict[str, Iterable["Tree"]]) -> None:
        self.kids = kids

    def count(self) -> int:
        return 1 + sum(kid.count() for group in self.kids.values() for kid in group)


def trees() -> None:
    leaf = Tree({})
    print(Tree({"a": [leaf], "b": (leaf, leaf)}).count())


class Shelf:
    def __init__(self) -> None:
        self.groups: dict[str, Iterable[int]] = {}
        self.again = self.groups


shelf = Shelf()
held = shelf.groups
taken = {1}
held["a"] = taken
held["b"] = (2,)
taken.add(4)
print(shelf.groups, held["a"] is taken, shelf.again)
every = [group for group in held.values()]
print(every, [sum(group) for group in every])
last = held["b"]
print(last)


items_of_one_type()
stored_items()
appended_items()
results_and_parameters()
walked_items()
extended_items()
displays_as_arguments()
another_default()
unknown_items()
trees()
