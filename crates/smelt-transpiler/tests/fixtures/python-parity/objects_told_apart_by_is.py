from dataclasses import dataclass
from enum import Enum, IntEnum
from typing import NamedTuple

class Color(Enum):
    RED = 1
    BLUE = 2

class Level(IntEnum):
    LOW = 1

class Plain:
    def __init__(self, n: int) -> None:
        self.n = n

class Sub(Plain):
    pass

class Eqs:
    def __init__(self, n: int) -> None:
        self.n = n
    def __eq__(self, other: object) -> bool:
        return True

class Pair(NamedTuple):
    a: int
    b: str

@dataclass
class D:
    xs: list[int]

def same(a: Plain | str | None, b: Plain | str | None) -> bool:
    return a is b

def told(a: Plain | list[int] | int | bool | str | None, b: Plain | list[int] | int | bool | str | None) -> bool:
    return a is b

def held(a: D | list[int], b: list[int]) -> tuple[bool, bool]:
    return a is b, b is not a

def equal_or_same(a: Eqs | list[int] | tuple[int, str], b: Eqs | list[int] | tuple[int, str]) -> tuple[bool, bool]:
    return a == b, a is b

def unions() -> None:
    p, xs = Plain(1), [1]
    print(told(p, p), told(p, Plain(1)), told(p, xs), told(xs, xs), told(xs, [1]), told(xs, p))
    print(told(1, True), told(True, True), told("a", "a"), told(None, None), told(None, 1), told(0, False))
    print(equal_or_same(Eqs(1), xs), equal_or_same(xs, Eqs(1)), equal_or_same(Eqs(1), Eqs(2)), equal_or_same(Eqs(1), (1, "a")), equal_or_same((1, "a"), xs))
    print(held(D(xs), xs), held(xs, xs), held([1], xs))

def members() -> None:
    p = Plain(1)
    s = Sub(1)
    print(same(p, p), same(p, s), same(None, None), same(p, None), same("a", "b"))
    both: list[Plain | Sub | Eqs] = [p, s, Eqs(1), Eqs(1)]
    print([x is y for x in both for y in both])
    print(both[0] is not both[1], both[0] is not p)
    xs = [1]
    d: D | list[int] = D(xs)
    l: D | list[int] = xs
    m: D | list[int] = [1]
    print(d is l, l is xs, l is m, m is not xs, l is l)
    c: Color | Plain = Color.RED
    e: Color | Plain = p
    print(c is Color.RED, c is Color.BLUE, e is p, e is Color.RED, c is c)
    q = Pair(1, "a")
    r: Pair | None = q
    t: Pair | str = Pair(1, "a")
    print(r is q, t is q, t is r, t == q, r is not None)
    n: int | bool | Plain = 1
    o: int | bool | Plain = True
    print(n is o, o is o, n == o)
    a, b = q
    first, *rest = [q, Pair(1, "a")]
    print(a, b, first is q, rest[0] is q, q.a, q[1], len(q), q._replace(a=2), hash(q) == hash(Pair(1, "a")), {q: 1}[Pair(1, "a")])

@dataclass(frozen=True)
class Frozen:
    size: float


def one_class() -> None:
    first, second = Pair(1, "a"), Pair(1, "a")
    alias = first
    print(first is second, first is alias, first is not second, first == second)
    print(first is Pair(1, "a"))
    pairs = [first, second]
    print(pairs[0] is first, pairs[1] is first, pairs[1] is pairs[0])
    nan = Frozen(float("nan"))
    frozen: list[Frozen | str] = [nan, "x", Frozen(float("nan"))]
    print(frozen[0] is nan, frozen[2] is nan, frozen[1] is nan, nan == nan)
    print(nan in [nan], [nan].count(nan), Frozen(float("nan")) in [nan])


unions()
members()
one_class()
