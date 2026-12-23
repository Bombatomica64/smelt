"""Values of no static type: `Any` and `object` slots."""

from collections.abc import Callable
from dataclasses import dataclass
from typing import Any


@dataclass
class Item:
    name: str
    value: Any


class Point:
    def __init__(self, x: int) -> None:
        self.x = x

    def __repr__(self) -> str:
        return f"Point({self.x})"


class Base:
    def name(self) -> str:
        return "base"


class Derived(Base):
    def name(self) -> str:
        return "derived"

    def __str__(self) -> str:
        return "<derived>"


def scalars() -> None:
    values: list[Any] = [3, 3.0, True, "3", None, 2**70]
    values.append(-0.5)
    for value in values:
        print(value, f"{value}", str(value), repr(value), not value)
    whole: Any = 3
    real: Any = 3.0
    text: Any = "3"
    flag: Any = True
    print(whole == real, whole == text, flag == 1, whole != 3, text == "3")
    print(whole is None, None is None, whole is whole, flag is True)
    print(values)


def arithmetic() -> None:
    a: Any = 7
    b: Any = 2.0
    s: Any = "ab"
    xs: Any = [1, 2]
    print(a + b, a - 1, a * a, a / 2, 1 + a, 10 - a, s + "c", "c" + s, s * 2)
    print(xs + [3], (1, 2) < (1, 3), a < 8, b >= a, s < "b", a > 6.5)
    a += 1
    b *= 2
    print(a, b)
    alias = xs
    xs += [3]
    print(alias, xs)
    pairs: list[tuple[Any, Any]] = [(a, s), (s, a), (xs, 1), (None, 1)]
    for left, right in pairs:
        try:
            print(left + right)
        except TypeError as error:
            print("TypeError:", error)
    try:
        print(s < 1)
    except TypeError as error:
        print("TypeError:", error)
    try:
        print(a / 0)
    except ZeroDivisionError:
        print("ZeroDivisionError")


def formats(value: Any, width: int) -> None:
    try:
        print(f"[{value:>6}] [{value:{width}}] [{value!r:>6}]")
        print(f"{value:.2f}")
    except TypeError as error:
        print("TypeError:", error)
    except ValueError as error:
        print("ValueError:", error)


def containers() -> None:
    xs = [1, 2]
    held: Any = xs
    xs.append(3)
    print(held, held == [1, 2, 3], held is xs, held == (1, 2, 3))
    back: list[int] = held
    back.append(4)
    print(xs, held)
    pair: Any = (1, "a")
    seen: Any = {"k": [1.0, None]}
    print(pair, seen, {1, 2} == {2, 1})
    table: dict[str, Any] = {"a": 1, "b": 2.0}
    table["c"] = True
    print(table, table.get("c"), table.get("z"), table.get("z", 4))
    for key, value in table.items():
        print(key, value)


def objects() -> None:
    point = Point(1)
    held: Any = point
    same: Point = held
    same.x = 5
    print(held, point.x, held is point, held == Point(5))
    base: Base = Derived()
    seen: Any = base
    again: Base = seen
    leaf: Derived = seen
    print(seen, again.name(), leaf.name())
    print(Item("n", 2.0), Item("n", 2.0) == Item("n", 2), Item("n", 1).value)


def functions() -> None:
    def step(n: int) -> int:
        return n + 1

    held: Any = step
    back: Callable[[int], int] = held
    print(back(1), held is step, held == step)


def dynamic(value: Any) -> Any:
    return value


def reads() -> None:
    held: Any = 4
    n: int = held
    maybe: int | None = held
    either: int | str = held
    print(n + 1, maybe, either)
    held = dynamic("text")
    try:
        n = held
        print(n + 1)
    except TypeError:
        print("not an int")


def make(flag: bool) -> object:
    return 1 if flag else None


scalars()
arithmetic()
for item in [3, 2.5, True, "ab", None, [1]]:
    formats(item, 8)
containers()
objects()
functions()
reads()
print(make(True), make(False), make(True) == 1)
