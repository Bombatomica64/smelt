"""Loops over a collection of a type parameter's values, in a generic class."""

from collections import Counter, OrderedDict, defaultdict, deque


class Graph[K]:
    def __init__(self) -> None:
        self.edges: OrderedDict[K, list[K]] = OrderedDict()
        self.seen: defaultdict[K, int] = defaultdict(int)
        self.names: Counter[K] = Counter()
        self.queue: deque[K] = deque()
        self.plain: dict[K, int] = {}

    def add(self, a: K, b: K) -> None:
        self.edges.setdefault(a, []).append(b)
        self.seen[a] += 1
        self.names.update([a, b])
        self.queue.append(b)
        self.plain[a] = 1

    def show(self) -> list[K]:
        out: list[K] = []
        for k in self.edges:
            out.append(k)
        for vs in self.edges.values():
            out.extend(vs)
        for k, n in self.seen.items():
            if n > 1:
                out.append(k)
        for k in self.names:
            out.append(k)
        for k in self.queue:
            out.append(k)
        return out

    def grow(self, extra: K) -> list[str]:
        told: list[str] = []
        try:
            for k in self.edges:
                self.edges[extra] = [k]
        except RuntimeError as e:
            told.append(str(e))
        try:
            for k in self.seen:
                self.seen[extra] = 0
        except RuntimeError as e:
            told.append(str(e))
        try:
            for k in self.queue:
                self.queue.append(k)
        except RuntimeError as e:
            told.append(str(e))
        try:
            for k in self.plain:
                self.plain[extra] = 2
        except RuntimeError as e:
            told.append(str(e))
        return told


def main() -> None:
    g: Graph[str] = Graph()
    g.add("x", "y")
    g.add("x", "z")
    g.add("y", "x")
    print(g.show())
    print(g.grow("new"))


main()
