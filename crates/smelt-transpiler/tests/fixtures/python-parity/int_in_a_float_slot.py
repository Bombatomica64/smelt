"""An `int` or a `bool` where a `float` is declared is stored as the `float`.

CPython keeps the object it is given, so it prints `3` where the generated
program prints `3.0`: `docs/python-differences.md`. The values are equal.
"""

from collections.abc import Callable, Iterator
from dataclasses import dataclass
from typing import TypeVar

T = TypeVar("T")


def show(x: float) -> None:
    print("argument", x)


def shown(x: float) -> None:
    print("repr", repr(x), f"{x!r}")


def optional(x: float | None, y: float = 2) -> None:
    print("optional", x, y)


def or_text(x: float | str) -> None:
    print("union", x)


def either(x: int | float) -> None:
    print("int | float", x)


def rest(*xs: float, **named: float) -> None:
    print("rest", sum(xs), list(named.values()))


show(3)
show(True)
show(x=4)
optional(3)
optional(None, True)
or_text(3)
or_text("a")
# A slot that names `int` takes the `int` itself.
either(3)
either(True)
rest(1, 2.5, True, a=3)


def pass_on(n: int | None, u: int | float, b: bool | None) -> None:
    optional(n)
    optional(b)
    optional(u)
    y: float | None = n
    z: float = u
    print("read back", y, z)


pass_on(3, 2, True)
pass_on(None, 2.5, None)


def call(f: Callable[[float], float]) -> None:
    print("callback", f(3), f(True))


def same(x: float) -> float:
    return x


call(same)
call(lambda x: x)

numbers = [1, 2]
xs: list[float] = []
xs.append(3)
xs.insert(0, 4)
xs.extend([5, 6])
xs.extend(numbers)
xs += numbers
xs[0] = 8
print("list", xs, numbers)

d: dict[str, float] = {"a": 1}
d["b"] = 2
d.setdefault("c", 3)
d.update({"d": 4})
d.update(e=5)
print("dict", d)

s: set[float] = {1}
s.add(2)
s.add(2.0)
print("set", sorted(s))


def two() -> tuple[int, str]:
    print("two runs once")
    return 1, "a"


p: tuple[float, str] = two()
print("tuple", p)


@dataclass
class Point:
    x: float
    y: float = 2


class Gauge:
    def __init__(self, level: float) -> None:
        self.level = level
        self.step: float = 1

    def set(self, level: float) -> None:
        self.level = level


point = Point(1)
gauge = Gauge(4)
print("fields", point, gauge.level, gauge.step)
point.y = 5
gauge.set(True)
print("fields", point, gauge.level)


class Fine(Gauge):
    def __init__(self, level: float) -> None:
        super().__init__(level)

    @staticmethod
    def half(x: float) -> float:
        return x

    @classmethod
    def of(cls, x: float) -> "Fine":
        return cls(x)


class Dial:
    def set(self, level: float) -> None:
        print("dial", level)


class Refused(Exception):
    def __init__(self, code: float) -> None:
        super().__init__("refused")
        self.code = code


def turn(device: Gauge | Dial, level: int) -> None:
    device.set(level)


print("members", Fine(1).level, Fine.half(2), Fine.of(True).level, Refused(3).code)
turn(gauge, 6)
turn(Dial(), 6)
print("fields", gauge.level)


def pair(a: T, b: T) -> list[T]:
    return [a, b]


# `T` is what accepts both.
print("pair", pair(1, 2.5), pair(2.5, 1), pair(1, 2))


def steps() -> Iterator[float]:
    yield 1
    yield 2.5


print("yielded", list(steps()))


pairs: dict[tuple[float, str], int] = {}


def check(k: int, n: int) -> None:
    """An `int` past the range of a `float` raises, as `float(n)` does."""
    try:
        if k == 0:
            show(n)
        if k == 1:
            xs.append(n)
        if k == 2:
            xs.extend([n])
        if k == 3:
            y: float | None = n
            print("kept", y is None)
        if k == 4:
            Point(n)
        if k == 5:
            d["big"] = n
        if k == 6:
            turn(gauge, n)
        if k == 7:
            print("made", Fine.of(n).level, Refused(n).code)
        if k == 8:
            pairs[(n, "n")] = k
        print("no error", k)
    except OverflowError as error:
        print(k, error)


for case in range(9):
    check(case, 7)
    check(case, 10**400)
print(len(xs), len(d))
shown(3)
