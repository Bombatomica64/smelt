from collections.abc import Callable, Iterable
from dataclasses import dataclass
from typing import NamedTuple, Protocol


class Point(NamedTuple):
    x: int
    y: int


@dataclass
class Row:
    cells: list[int]


class Scorer(Protocol):
    def score(self, n: int) -> float: ...


def spread(ps: Iterable[Point], f: Callable[[Point], int] = lambda p: p.x) -> list[int]:
    return [f(p) for p in ps]


def rows(xs: Iterable[Iterable[int]]) -> list[Row]:
    return [Row([c for c in x]) for x in xs]


def best[S: Scorer](ss: Iterable[S], n: int) -> S | None:
    top: S | None = None
    for s in ss:
        if top is None or s.score(n) > top.score(n):
            top = s
    return top


class Boom(Exception):
    pass


def check(xs: Iterable[int]) -> int:
    n = 0
    for x in xs:
        if x < 0:
            raise Boom("neg")
        n += 1
    return n
