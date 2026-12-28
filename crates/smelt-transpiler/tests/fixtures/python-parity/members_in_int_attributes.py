from collections.abc import Callable
from enum import IntEnum
from typing import NamedTuple


class Level(IntEnum):
    LOW = 1
    HIGH = 3


class Point(NamedTuple):
    x: int
    y: int


class Base:
    kind: int = Level.LOW

    def __init__(self, n: int) -> None:
        self.n = n
        self.opt: int | None = None

    def level(self) -> int:
        return self.n


class Child(Base):
    kind = Level.HIGH

    def level(self) -> Level:
        return Level.HIGH


def flag() -> bool:
    return True


def call(f: Callable[[], int]) -> int:
    return f()


def pair() -> tuple[int, int]:
    return Level.LOW, 2


def both(c: bool) -> int | str:
    return Level.LOW if c else "x"


p = Point(Level.LOW, 5)
print(p, p.x is Level.LOW, p._replace(y=Level.HIGH))
b = Base(Level.LOW)
c = Child(2)
b.opt = Level.HIGH
print(
    repr(b.n),
    repr(b.opt),
    repr(b.kind),
    repr(c.kind),
    repr(b.level()),
    [x.level() for x in (b, c)],
)
print(call(flag), pair(), both(True), repr(both(True)), both(False))
a, z = pair()
print(
    repr(a),
    a == z,
    a < z,
    a & 1,
    a | 2,
    a << 3,
    ~a,
    -a,
    divmod(a, 2),
    a**2,
    a / 2,
    a // 1,
)
xs: list[int] = [3, Level.LOW, 2]
xs.sort()
print(
    xs,
    sorted(xs, reverse=True),
    xs[xs[0]],
    xs * 2,
    xs == [1, 2, 3],
    Level.LOW in xs,
    xs.index(1),
)
total = 0
for x in xs:
    total += x
print(
    total,
    max(xs),
    min(xs),
    repr(min(xs)),
    sum(xs),
    bool(xs[0]),
    str(xs[0]),
    "ab" * xs[0],
)
w: dict[int, list[int]] = {}
w.setdefault(Level.LOW, []).append(Level.HIGH)
w.setdefault(1, []).append(4)
print(w, w[1], {k: v for k, v in w.items()}, dict(w), w.pop(1), w)
nested: list[tuple[int, dict[str, int]]] = [(Level.LOW, {"a": Level.HIGH})]
print(nested)
