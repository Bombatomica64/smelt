"""Empty containers that go to a place of a declared type and are filled after."""

from collections import Counter, defaultdict
from typing import Any


class Book:
    def __init__(self) -> None:
        self.totals: dict[str, Counter] = {}
        self.rows: dict[str, list[Any]] = {}
        self.last: list[Any] = []
        self.all: list[list[Any]] = []

    def add(self, name: str) -> None:
        self.totals[name] = totals = Counter()
        totals["a"] += 1
        row = []
        self.rows[name] = row
        row.append("x")
        self.last = last = []
        last.append(2)
        one = []
        self.all.append(one)
        one.append("one")


def losses(n: int) -> dict[int, tuple[int, int]]:
    found: dict[int, tuple[int, int]] = defaultdict(lambda: (0, 0))
    for i in range(n):
        every, own = found[i % 2]
        found[i % 2] = (every + 1, own + i)
    return found


book = Book()
book.add("k")
book.add("m")
print(book.totals, book.rows, book.last, book.all)


def use() -> None:
    again = losses(3)
    print(again[0], again[7])
    again = losses(1)
    print(again[0][1], dict(again))


use()
