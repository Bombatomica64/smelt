from enum import IntEnum


class Level(IntEnum):
    LOW = 1
    HIGH = 3


def top() -> Level:
    return Level.HIGH
