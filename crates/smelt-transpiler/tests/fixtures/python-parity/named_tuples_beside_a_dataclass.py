from dataclasses import dataclass, field
from typing import NamedTuple


# sl2
class PSl2(NamedTuple):
    a: str
    n: int


class Q:
    __slots__ = ("_v",)

    def __init__(self, v: int) -> None:
        self._v = v


p = PSl2("x", 2)
print(p.a.upper(), p.n, p, Q(1)._v)


@dataclass
class D:
    k: int


print(D(1))


# e5 dataclass namedtuple
@dataclass
class Page[T]:
    items: list[T]
    n: int = 0
    tags: list[str] = field(default_factory=list)

    def first(self) -> T | None:
        return self.items[0] if self.items else None


class Hit[T](NamedTuple):
    v: T
    score: float


def top[T](hs: list[Hit[T]]) -> T:
    return max(hs, key=lambda h: h.score).v


print(
    Page([1, 2]),
    Page(["a"]).first(),
    top([Hit("a", 1.0), Hit("b", 2.0)]),
    Hit(1, 0.5),
    Page([1]) == Page([1]),
)


# slots gen
class PSlotsGen[T]:
    __slots__ = ("_v",)

    def __init__(self, v: T) -> None:
        self._v = v

    def get(self) -> T:
        return self._v


print(PSlotsGen(1).get() + 1, PSlotsGen("a").get())


# beside a plain tuple
class Spot(NamedTuple):
    x: int
    y: int


spot = Spot(3, 4)
print(spot == (3, 4), (3, 4) == spot, spot != (3, 4), spot == (3, 5))
print(spot < (3, 5), (4, 0) > spot, spot == (3, 4, 5), [spot] == [Spot(3, 4)])
