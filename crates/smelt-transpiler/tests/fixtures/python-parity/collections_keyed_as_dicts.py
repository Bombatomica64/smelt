"""`Counter`, `defaultdict` and `OrderedDict` find a key as a `dict` does."""

from collections import Counter, OrderedDict, defaultdict


class Row:
    def __init__(self, n: int) -> None:
        self.n = n


class Same:
    def __init__(self, n: int) -> None:
        self.n = n

    def __eq__(self, other: object) -> bool:
        return isinstance(other, Same) and self.n == other.n

    def __hash__(self) -> int:
        return hash(self.n)

    def __repr__(self) -> str:
        return f"Same({self.n})"


seen: defaultdict[float, list[str]] = defaultdict(list)
seen[1.5].append("a")
seen[1.5].append("b")
seen[-0.0].append("z")
seen[0.0].append("y")
print(dict(seen), 2.0 in seen, seen.get(9.0), len(seen))
order: OrderedDict[float, int] = OrderedDict()
order[2.5] = 1
order[1.5] = 2
order.move_to_end(2.5)
print(order, list(order.items()), order.pop(1.5))
counts = Counter([0.5, 0.25, 0.5])
counts.update([0.25, 0.25])
print(counts, counts.most_common(1), sum(counts.values()), counts[7.5])
pairs = Counter([(1, 0.5), (1, 0.5), (2, 0.5)])
print(pairs, pairs[(1, 0.5)])
print(counts == Counter([0.25, 0.25, 0.25, 0.5, 0.5]), counts - Counter([0.5]))
a, b = Row(1), Row(1)
rows = Counter([a, b, a])
print(rows[a], rows[b], rows[Row(1)], [row.n for row in rows])
rows_held: defaultdict[Row, list[int]] = defaultdict(list)
rows_held[a].append(1)
rows_held[b].append(2)
rows_held[a].append(3)
print(rows_held[a], rows_held[b], a in rows_held, Row(1) in rows_held)
same = Counter([Same(1), Same(2), Same(1)])
print(same, same[Same(1)], Same(2) in same)
ranks: OrderedDict[Same, str] = OrderedDict([(Same(1), "x"), (Same(2), "y")])
ranks[Same(1)] = "z"
print(ranks, ranks.popitem())
groups: defaultdict[Same, int] = defaultdict(int)
groups[Same(3)] += 1
groups[Same(3)] += 1
print(dict(groups))
