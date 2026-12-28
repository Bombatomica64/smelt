"""Each operator of instances, by the method of the left operand or of the right one."""

from __future__ import annotations

from dataclasses import dataclass
from enum import Enum, IntEnum
from functools import reduce
from typing import Any, Protocol, Self, TypeVar


class M:
    def __init__(self, n: int) -> None:
        self.n = n

    def __repr__(self) -> str:
        return f"M({self.n})"

    def __add__(self, o: object) -> M:
        if isinstance(o, M):
            return M(self.n + o.n)
        if isinstance(o, int):
            return M(self.n + o)
        return NotImplemented

    __radd__ = __add__

    def __sub__(self, o: M | int) -> M:
        return M(self.n - (o.n if isinstance(o, M) else o))

    def __rsub__(self, o: int) -> M:
        return M(o - self.n)

    def __mul__(self, k: float) -> float:
        return self.n * k

    def __truediv__(self, k: int) -> float:
        return self.n / k

    def __floordiv__(self, k: int) -> int:
        return self.n // k

    def __mod__(self, k: int) -> str:
        return f"{self.n}%{k}"

    def __pow__(self, k: int) -> M:
        return M(self.n**k)

    def __lshift__(self, k: int) -> list[int]:
        return [self.n, k]

    def __rrshift__(self, k: str) -> str:
        return k + ">>" + str(self.n)

    def __and__(self, o: M) -> bool:
        return self.n > 0 and o.n > 0

    def __or__(self, o: M) -> tuple[int, int]:
        return (self.n, o.n)

    def __xor__(self, o: M) -> set[int]:
        return {self.n, o.n}

    def __rfloordiv__(self, k: int) -> int:
        return k // self.n

    def __rmod__(self, k: int) -> int:
        return k % self.n

    def __rpow__(self, k: int) -> int:
        return k**self.n

    def __rtruediv__(self, k: float) -> float:
        return k / self.n


def each_operator() -> None:
    a, b = M(7), M(2)
    print(a + b, a + 1, 1 + a, a - b, a - 1, 10 - a)
    print(a * 1.5, a / 2, a // 2, a % 4, a**2)
    print(a << 3, "x" >> a, a & b, a | b, sorted(a ^ b))
    print(15 // a, 15 % a, 2**a, 3.5 / a)
    print(sum([a, b]), sum([a, b], M(100)), sum([a, b], 5))
    try:
        print(a + "x")
    except TypeError as e:
        print(e)
    try:
        print("x" + a)
    except TypeError as e:
        print(e)
    print(a.__add__(b), a.__add__(3))
    c = a
    c += 1
    c -= b
    print(a, c)
    items = [M(1), M(2)]
    items[0] += 5
    items[1] -= 1
    print(items)
    d = {"k": M(1)}
    d["k"] += M(2)
    print(d)


class Addable(Protocol):
    def __add__(self, other: Self, /) -> Self: ...


T = TypeVar("T", bound=Addable)


def total(xs: list[T]) -> T:
    r = xs[0]
    for x in xs[1:]:
        r = r + x
    return r


@dataclass(frozen=True)
class Vec:
    x: int
    y: int

    def __add__(self, o: Vec) -> Vec:
        return Vec(self.x + o.x, self.y + o.y)

    def __neg__(self) -> Vec:
        return Vec(-self.x, -self.y)

    def __mul__(self, k: int | Vec) -> int | Vec:
        if isinstance(k, Vec):
            return self.x * k.x + self.y * k.y
        return Vec(self.x * k, self.y * k)

    def __matmul__(self, o: Vec) -> int:
        return self.x * o.x + self.y * o.y

    def __abs__(self) -> int:
        return abs(self.x) + abs(self.y)


class Box[U]:
    def __init__(self, v: U) -> None:
        self.v = v

    def __add__(self, o: Box[U]) -> Box[U]:
        return Box(o.v)

    def __or__[W](self, o: Box[W]) -> Box[W]:
        return Box(o.v)


def both(p: Vec, q: Vec) -> Vec:
    return p + q


def of_types() -> None:
    a, b = Vec(1, 2), Vec(3, 4)
    print(a + b, -a, abs(Vec(-1, 2)), a * 3, a * b, a @ b)
    print(total([a, b]), total([1, 2]), total(["p", "q"]))
    print(reduce(both, [a, b, a]))
    print(sum([a, b], Vec(0, 0)))
    print((Box(1) + Box(2)).v, (Box(1) | Box("s")).v)
    m: Vec | int = a if a.x == 1 else 3
    print(m + b if isinstance(m, Vec) else m)
    n: list[Vec | int] = [a, 5]
    for v in n:
        print(v * 2)


class Color(Enum):
    RED = 1
    BLUE = 2

    def __or__(self, o: Color) -> str:
        return self.name + "|" + o.name


class Lvl(IntEnum):
    A = 1
    B = 2


class Money:
    def __init__(self, c: int) -> None:
        self.c = c

    def __add__(self, o: Money | int) -> Money:
        if isinstance(o, Money):
            return Money(self.c + o.c)
        return Money(self.c + o)

    def __radd__(self, o: int) -> Money:
        return self + o

    def __mul__(self, k: float) -> Money:
        return Money(int(self.c * k))

    __rmul__ = __mul__

    def __sub__(self, o: Money) -> Money:
        if self.c < o.c:
            raise ValueError("negative")
        return Money(self.c - o.c)

    def __lt__(self, o: Money) -> bool:
        return self.c < o.c

    def __repr__(self) -> str:
        return f"{self.c}c"

    __str__ = __repr__


@dataclass
class Line:
    price: Money
    n: int

    def cost(self) -> Money:
        return self.price * self.n


def make(n: int) -> Money | None:
    return Money(n) if n else None


class Wallet:
    total: Money = Money(0)

    def __init__(self) -> None:
        self.each: dict[str, Money] = {}
        self.best: Money | None = None

    def put(self, k: str, m: Money) -> None:
        self.each[k] = self.each.get(k, Money(0)) + m
        Wallet.total += m
        if self.best is None or self.best < m:
            self.best = m


def twice(x: Any) -> Any:
    return x + x


def in_programs() -> None:
    print(Color.RED | Color.BLUE, Lvl.A + Lvl.B, Lvl.A | Lvl.B)
    m = Money(5)
    print(m + m, m + 1, 1 + m, 2 * m, m * 1.5, 0.5 * m, m + Lvl.B, True + m)
    try:
        m - Money(9)
    except ValueError as e:
        print(e)
    lines = [Line(Money(3), 2), Line(Money(1), 7)]
    print(sum(x.cost() for x in lines), sum((x.cost() for x in lines), Money(0)))
    print(sum([[1], [2, 3]], []))
    n = make(3)
    if n is not None:
        print(n + 1)
    w = Wallet()
    w.put("a", m)
    w.put("a", m)
    w.put("b", Money(9))
    print(w.each, w.best, Wallet.total)
    w.each["b"] += 1
    if w.best is not None:
        w.best += 1
    print(w.each, w.best)
    print(
        twice(m),
        twice(3),
        sorted([Money(3), Money(1)]),
        max(lines, key=lambda x: x.cost()).n,
    )
    f = lambda a, b: a + b
    print(f(m, m))
    ms = [Money(i) for i in range(3)]
    print([a + b for a, b in zip(ms, ms)], [i * k for i, k in zip(ms, (1, 2, 3))])
    t: Money | int = 4 if m.c == 5 else m
    print(t + m, m + t)


each_operator()
of_types()
in_programs()
