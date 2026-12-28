from collections.abc import Iterable, Mapping, Sequence
from enum import IntEnum, StrEnum


class Level(IntEnum):
    LOW = 1
    HIGH = 3


class Color(StrEnum):
    RED = "red"


def by_name(m: Mapping[str, int]) -> dict[str, int]:
    return dict(m)


def by_level(m: Mapping[Level, int]) -> dict[int, int]:
    return {k: v for k, v in m.items()}


def unique(xs: Iterable[int]) -> set[int]:
    return set(xs)


def fixed(xs: Iterable[int]) -> tuple[int, ...]:
    return tuple(xs)


def whole(xs: Sequence[int]) -> Sequence[int]:
    return xs


def grown(xs: Sequence[int]) -> list[int]:
    out = list(xs)
    out.append(9)
    return out


def floats(m: Mapping[str, float]) -> dict[str, float]:
    return dict(m)


def names(xs: Iterable[str]) -> list[str]:
    return list(xs)


print(by_name({"a": Level.LOW}), by_level({Level.LOW: Level.HIGH}))
print(
    unique([Level.HIGH]), fixed([Level.HIGH]), whole([Level.HIGH]), grown([Level.LOW])
)
print(names([Color.RED])[0], names(["a"]))
