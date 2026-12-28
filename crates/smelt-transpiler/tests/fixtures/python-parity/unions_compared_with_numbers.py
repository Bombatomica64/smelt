"""A union of numbers and texts compares by the member it holds, with any of them."""

from enum import IntEnum, StrEnum


class Level(IntEnum):
    LOW = 1


class Color(StrEnum):
    RED = "red"


def is_flag_or_level(n: int) -> bool:
    return n is True or isinstance(n, Level)


def one(n: int | str) -> tuple[bool, bool, bool]:
    return n == 1, 1 == n, n != 1


def red(n: int | str) -> tuple[bool, bool]:
    return n == "red", n == Color.RED


def mixed(n: int | str | None, x: float) -> tuple[bool, bool]:
    return n == x, n is None


def two(a: int | str, b: float | str | None) -> bool:
    return a == b


def maybe(a: int | None, b: int | str) -> bool:
    return a == b


def main() -> None:
    print(is_flag_or_level(True), is_flag_or_level(1))
    print(one(True), one(1), one("1"), one(Level.LOW), one(False))
    print(red("red"), red(Color.RED), red(1))
    print(mixed(True, 1.0), mixed(None, 1.0), mixed(2**53 + 1, 2.0**53))
    print(mixed("a", 1.0), mixed(2**53, 2.0**53), mixed(1, float("nan")))
    print(two(True, 1.0), two("a", "a"), two(2**53 + 1, 2.0**53), two(1, None))
    print(maybe(1, True), maybe(None, 1), maybe(Level.LOW, 1), maybe(1, "1"))


main()
