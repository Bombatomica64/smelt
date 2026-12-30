"""`int` and `float` of values that have no static type."""

import re
from enum import IntEnum, StrEnum
from typing import Any


class Size(IntEnum):
    """A number with a name."""

    SMALL = 3


class Word(StrEnum):
    """A text with a name."""

    TEN = "10"


class Whole:
    """What converts to an `int`."""

    def __int__(self) -> int:
        """Return its number."""
        return 12


class Part:
    """What converts to a `float`."""

    def __float__(self) -> float:
        """Return its number."""
        return 2.5


class Place:
    """What is an index."""

    def __index__(self) -> int:
        """Return its place."""
        return 7


def shown(value: Any) -> None:
    """Print both conversions of a value, or why there is none."""
    try:
        print(int(value), end=" ")
    except (TypeError, ValueError, OverflowError) as error:
        print(type(error).__name__, error, end=" ")
    try:
        print(float(value))
    except (TypeError, ValueError, OverflowError) as error:
        print(type(error).__name__, error)


def twice(found: re.Match[str]) -> str:
    """Return the text with its number doubled."""
    return f"{found.group('name')}={int(found.group(2)) * 2}"


def half(found: re.Match[str]) -> str:
    """Return half of a number, or of nothing."""
    return str(float(found[1] or 0) / 2)


def decimal(found: re.Match[str]) -> str:
    """Return a hexadecimal number in tens."""
    return str(int(found.group(1), 16))


for item in [
    3,
    2**70,
    True,
    -2.75,
    float("inf"),
    float("nan"),
    " 42 ",
    "1_0",
    "x",
    "",
    "1.5",
]:
    shown(item)
for item in [
    Size.SMALL,
    Word.TEN,
    Whole(),
    Part(),
    Place(),
    None,
    [1],
    {"a": 1},
    2**2000,
]:
    shown(item)
print(re.sub(r"(?P<name>[a-z]+)=(\d+)", twice, "a=1, bc=21; d"))
print(re.sub(r"<(\d*)>", half, "<3> <>"))
print(re.sub(r"0x([0-9a-f]+)", decimal, "0xff + 0x10"))
