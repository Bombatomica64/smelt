"""The places that keep the text of a `StrEnum` member and not its class (`docs/python-differences.md`)."""

from collections import deque
from collections.abc import Callable
from enum import StrEnum


class Color(StrEnum):
    RED = "red"
    BLUE = "blue"


def is_color(value: str) -> bool:
    return isinstance(value, Color)


def first(names: list[str]) -> bool:
    return isinstance(names[0], Color)


def any_in(
    names: set[str], pair: tuple[str, int], queue: deque[str]
) -> tuple[bool, bool, bool]:
    return (
        any(isinstance(name, Color) for name in names),
        isinstance(pair[0], Color),
        isinstance(queue[0], Color),
    )


def of_table(by_name: dict[str, int], names: dict[int, str]) -> tuple[bool, bool]:
    return any(isinstance(key, Color) for key in by_name), isinstance(names[1], Color)


def asked(
    question: Callable[[str], bool], answer: Callable[[], str]
) -> tuple[bool, bool]:
    return question(Color.RED), isinstance(answer(), Color)


def red() -> str:
    return Color.RED


def kept(names: list[str | Color], colors: list[Color]) -> tuple[bool, bool]:
    return isinstance(names[0], Color), isinstance(colors[0], Color)


names: list[str] = [Color.RED, "green"]
print(first(names), names, "red" in names, Color.RED in names, names.index(Color.RED))
print(any_in({Color.RED}, (Color.RED, 1), deque([Color.RED])))
print(of_table({Color.RED: 1}, {1: Color.BLUE}))
print(asked(is_color, red))
print(kept([Color.RED, "x"], [Color.BLUE]))
table: dict[str, int] = {Color.RED: 1}
print(sorted(names) == ["green", "red"], table["red"], table[Color.RED])
