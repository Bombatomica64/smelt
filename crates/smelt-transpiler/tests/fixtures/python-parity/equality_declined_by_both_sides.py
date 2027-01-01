from enum import IntEnum
from typing import Any, NamedTuple


class Point(NamedTuple):
    a: int


class Level(IntEnum):
    ONE = 1


class Near:
    """Equal to a point and to a level of its number."""

    def __init__(self, n: int) -> None:
        self.n = n

    def __eq__(self, other: object) -> bool:
        if isinstance(other, Point):
            return other.a == self.n
        if isinstance(other, Level):
            return int(other) == self.n
        return NotImplemented


class NearPoint:
    """Equal to a point alone."""

    def __init__(self, n: int) -> None:
        self.n = n

    def __eq__(self, other: object) -> bool:
        if isinstance(other, (Point, str)):
            return True
        return NotImplemented


class A(NamedTuple):
    a: int

    def __eq__(self, other: object) -> bool:
        return NotImplemented


class B(NamedTuple):
    a: int

    def __eq__(self, other: object) -> bool:
        return NotImplemented


class K(IntEnum):
    ONE = 1

    def __eq__(self, other: object) -> bool:
        return NotImplemented


class M(IntEnum):
    ONE = 1

    def __eq__(self, other: object) -> bool:
        return NotImplemented


class D:
    def __eq__(self, other: object) -> bool:
        return NotImplemented


class Yes:
    def __eq__(self, other: object) -> bool:
        return True


def same(x: Any, y: Any) -> bool:
    return x == y


def differs(x: Any, y: Any) -> bool:
    return x != y


def main() -> None:
    near = Near(1)
    print(near == Point(1), Point(1) == near, near != Point(1), Point(1) != near)
    print(near != Point(2), Point(2) != near)
    print(near == Level.ONE, Level.ONE == near, near != Level.ONE, Level.ONE != near)
    print(NearPoint(1) == Point(3), NearPoint(1) != Point(3), NearPoint(1) == Level.ONE, Level.ONE != NearPoint(1))

    # Two that write an `__eq__` and both decline are equal if they are one object.
    a = A(1)
    print(same(a, B(1)), same(a, a), same(a, (1,)), same((1,), a), same(a, Point(1)), same(Point(1), a))
    print(same(a, D()), same(a, Yes()), same(Yes(), a), a == B(1), a == Point(1), [a] == [B(1)])
    print(differs(a, B(1)), differs(a, a), differs(a, (1,)), differs(a, Point(1)), differs(a, D()))
    print(same(K.ONE, M.ONE), same(K.ONE, K.ONE), same(K.ONE, 1), same(1, K.ONE), same(K.ONE, D()), K.ONE == M.ONE)
    d = D()
    print(same(d, d), same(d, D()), same(d, 1), same(None, d))


main()
