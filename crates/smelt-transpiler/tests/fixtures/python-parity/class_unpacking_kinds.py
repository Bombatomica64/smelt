"""Assignments to several names in the body of a class."""

import enum
from dataclasses import dataclass
from enum import Enum, IntEnum
from typing import NamedTuple


def pair(first: int) -> tuple[int, int]:
    return first + 1, first + 2


def several() -> list[int]:
    return [5, 6, 7]


class Color(Enum):
    RED, GREEN = range(2)


class Level(IntEnum):
    LOW, HIGH = range(1, 9, 4)


print([member.name for member in Color], len(Color), Color.RED, Color(1), list(Color))
print([int(level) for level in Level], len(Level), Level.HIGH > Level.LOW)


@dataclass
class Point:
    x: int
    LEFT, RIGHT = pair(3)


print(Point(1), Point.LEFT, Point(2).RIGHT, Point(1) == Point(1))


class Spot(NamedTuple):
    x: int
    y: int = 2
    NEAR, FAR = pair(7)


print(Spot(1), len(Spot(1)), Spot(3)[0], Spot.NEAR)


class Box:
    BASE = 4
    A, B = pair(BASE)
    FIRST, *REST = several()
    (C, D), E = pair(A), B

    def total(self) -> int:
        return self.A + self.B + self.C + self.D + self.E


print(Box.A, Box.B, Box.FIRST, Box.REST, Box().total())
