"""Attributes of an instance of a class in a value of type `Any`, read and stored."""

from dataclasses import dataclass
from typing import Any


class P:
    kind = "p"

    def __init__(self, n: int) -> None:
        self.n = n
        self.tags: list[str] = []

    @property
    def double(self) -> int:
        return self.n * 2

    @double.setter
    def double(self, value: int) -> None:
        self.n = value // 2


class Q(P):
    def __init__(self, n: int) -> None:
        super().__init__(n)
        self.extra: str | None = None

    @property
    def double(self) -> int:
        return self.n * 3

    @double.setter
    def double(self, value: int) -> None:
        self.n = value // 3


@dataclass
class D:
    n: str
    late: float = 0.5


def show(a: Any) -> None:
    print(a.n)
    try:
        print(a.double)
    except AttributeError as error:
        print(error)
    try:
        print(a.extra)
    except AttributeError as error:
        print(error)


def change(a: Any) -> None:
    a.n = 9
    a.n += 1
    a.tags.append("x")
    print(a.n, a.tags)


for one in (P(1), Q(2), D("d")):
    show(one)
p = P(3)
change(p)
print(p.n, p.tags)
q: Any = Q(4)
q.extra = "e"
q.extra = None
print(q.extra, q.kind)
rows: list[Any] = [D("x"), D("y", 1.5)]
print([r.n for r in rows], sum(r.late for r in rows))
