"""Operator methods of a class, reached through values of no static type."""

from typing import Any, Self


class Money:
    def __init__(self, cents: int) -> None:
        self.cents = cents

    def __mod__(self, other: int) -> "Money":
        return Money(self.cents % other)

    def __rfloordiv__(self, other: int) -> int:
        return other // self.cents

    def __lshift__(self, other: int) -> "Money":
        return Money(self.cents << other)

    def __iand__(self, other: int) -> Self:
        self.cents &= other
        return self

    def __neg__(self) -> "Money":
        return Money(-self.cents)

    def __invert__(self) -> str:
        return f"~{self.cents}"

    def __repr__(self) -> str:
        return f"Money({self.cents})"


def pick(value: object) -> Any:
    return value


def refused(left: Any, right: Any) -> str:
    try:
        return repr(left**right)
    except TypeError as error:
        return str(error)


one = pick(Money(17))
print(one % 5, 100 // one, one << 2, -one, ~one)
other = one
one &= 3
print(one, other, one is other)
print(refused(one, "x"))
print(refused(5, one))
try:
    print(+one)
except TypeError as error:
    print(error)
count = pick(9)
count //= 2
count **= 3
count ^= 1
print(count)
