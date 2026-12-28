from collections.abc import Callable
from enum import IntEnum


class Level(IntEnum):
    LOW = 1


def level() -> Level:
    return Level.LOW


def called(f: Callable[[], int]) -> int:
    return f()


print([called(level)])
