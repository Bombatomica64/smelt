"""A type parameter that a function or a class keys a collection by."""

from collections import Counter, defaultdict
from collections.abc import Hashable
from typing import Generic, TypeVar

K = TypeVar("K", bound=Hashable)


def tally(items: list[K]) -> Counter[K]:
    return Counter(items)


def grouped(items: list[K]) -> dict[K, int]:
    found: defaultdict[K, int] = defaultdict(int)
    for item in items:
        found[item] += 1
    return dict(found)


class Bag(Generic[K]):
    def __init__(self) -> None:
        self.counts: Counter[K] = Counter()

    def add(self, item: K) -> int:
        self.counts[item] += 1
        return self.counts[item]


def distinct(items: list[K]) -> int:
    seen: set[K] = set()
    for item in items:
        seen.add(item)
    return len(seen)


def most(items: list[K]) -> int:
    return max(Counter(items).values())


class Row:
    pass


row = Row()
print(tally([1.5, 1.5])[1.5], tally(["a"])["a"], tally([row, row])[row])
print(grouped([1.5, 1.5]), grouped([row, row])[row])
bag: Bag[float] = Bag()
bag.add(0.5)
print(bag.add(0.5))
rows: Bag[Row] = Bag()
print(rows.add(row), rows.add(Row()))
print(distinct([row, Row(), row]), distinct([1.5, 1.5]), most([row, row]))
