from collections.abc import Iterable
from enum import IntEnum


class Level(IntEnum):
    LOW = 1


def listed(xs: Iterable[int]) -> list[int]:
    return list(xs)


print(listed({Level.LOW}))
