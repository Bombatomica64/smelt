from enum import IntEnum
from typing import Any


class Level(IntEnum):
    LOW = 1
    HIGH = 3


def read(value: Any) -> int:
    n: int = value
    return n


def items(value: Any) -> list[int]:
    return value


a = read(Level.LOW)
print(
    repr(a),
    a + 1,
    a is Level.LOW,
    isinstance(a, Level),
    type(a).__name__,
    repr(read(5)),
    repr(read(True)),
)
print(items([Level.HIGH, 2]))
