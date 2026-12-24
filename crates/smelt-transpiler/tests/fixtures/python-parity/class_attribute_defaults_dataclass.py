"""A dataclass over a class with attribute values, and the other way round."""

from dataclasses import dataclass
from typing import ClassVar


class Base:
    name: str = "base"
    limit: ClassVar[int] = 1


@dataclass
class Record(Base):
    n: int = 3
    limit: ClassVar[int] = 9


@dataclass
class Point:
    x: int = 1


class Marked(Point):
    mark: int = 4


print(
    Record().name,
    Record(4),
    Record().limit,
    Record.limit,
    Base().limit,
    Marked().x + Marked().mark,
    Marked(5).x,
)
