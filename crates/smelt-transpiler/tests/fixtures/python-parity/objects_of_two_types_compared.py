from dataclasses import dataclass
from enum import Enum, IntEnum
from typing import Generic, NamedTuple, TypeVar


# Two classes with a class below both: they are equal when they are one object.
class Swimmer:
    def __init__(self) -> None:
        self.depth = 1


class Flyer:
    def __init__(self) -> None:
        self.height = 1


class Duck(Swimmer, Flyer):
    def __init__(self) -> None:
        Swimmer.__init__(self)
        Flyer.__init__(self)


def same_animals(ones: list[Swimmer], others: list[Flyer]) -> bool:
    return ones == others


def same_animal(one: Swimmer | int, other: Flyer | str) -> bool:
    return one == other


duck = Duck()
twin = Duck()
print(same_animals([duck], [twin]), same_animals([duck], [duck]), same_animals([Swimmer()], [Flyer()]))
print(same_animal(duck, twin), same_animal(duck, duck), same_animal(Swimmer(), Flyer()), same_animal(3, duck))


# The same with dataclasses, whose fields say it for two objects of one class.
@dataclass
class Width:
    width: int


@dataclass
class Height:
    height: int


@dataclass
class Area(Width, Height):
    pass


def same_sizes(ones: list[Width], others: list[Height]) -> bool:
    return ones == others


area = Area(1, 2)
equal = Area(1, 2)
print(same_sizes([area], [equal]), same_sizes([area], [area]), same_sizes([Width(1)], [Height(1)]))
area.width = 5
print(same_sizes([area], [equal]), same_sizes([area], [area]))


# A member of an `Enum` is itself alone, one of an `IntEnum` is its number too.
class Plain(Enum):
    ONE = 1


class Other(Enum):
    ONE = 1


class Number(IntEnum):
    ONE = 1


def member_and_number(one: Plain | int, other: Number | str) -> bool:
    return one == other


def two_members(one: Plain | int, other: Other | str) -> bool:
    return one == other


def one_enum(one: Plain | int, other: Plain | str) -> bool:
    return one == other


print(member_and_number(Plain.ONE, Number.ONE), member_and_number(1, Number.ONE), member_and_number(2, Number.ONE))
print(two_members(Plain.ONE, Other.ONE), one_enum(Plain.ONE, Plain.ONE), one_enum(1, Plain.ONE))


# A named tuple is a tuple.
class Point(NamedTuple):
    x: int
    y: int


class Size(NamedTuple):
    width: int
    height: float


def point_and_tuple(one: Point | int, other: tuple[int, int] | str) -> bool:
    return one == other


def point_and_size(one: Point | int, other: Size | str) -> bool:
    return one == other


def points(ones: list[Point], others: list[tuple[int, int]]) -> bool:
    return ones == others


print(point_and_tuple(Point(1, 2), (1, 2)), point_and_tuple(Point(1, 2), (1, 3)), point_and_tuple(1, "a"))
print(point_and_size(Point(1, 2), Size(1, 2.0)), point_and_size(Point(1, 2), Size(1, 2.5)))
print(points([Point(1, 2)], [(1, 2)]), points([Point(1, 2)], [(2, 1)]))


# One generic class at two type arguments.
T = TypeVar("T")


@dataclass
class Box(Generic[T]):
    held: T


class Crate(Generic[T]):
    def __init__(self, held: T) -> None:
        self.held = held


def boxes(one: Box[int] | int, other: Box[float] | str) -> bool:
    return one == other


def crates(one: Crate[int] | int, other: Crate[float] | str) -> bool:
    return one == other


print(boxes(Box(1), Box(1.0)), boxes(Box(1), Box(2.0)), boxes(1, Box(1.0)), crates(Crate(1), Crate(1.0)))
