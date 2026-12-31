from dataclasses import dataclass
from typing import Generic, NamedTuple, TypedDict, TypeVar


# A dataclass and a class below it that is none: the class of the object says which fields count.
@dataclass
class Point:
    a: int


class Below(Point):
    pass


class Lower(Below):
    pass


def same_points(xs: list[Point], ys: list[Below]) -> bool:
    return xs == ys


def same_point(x: Point | int, y: Below | str) -> bool:
    return x == y


one = Below(1)
twin = Below(1)
print(same_points([one], [twin]), same_points([Point(1)], [twin]), same_points([one], [one]), same_points([Lower(1)], [Lower(1)]))
print(same_point(one, twin), same_point(Point(1), twin), same_point(one, one), same_point(Lower(1), Lower(1)), same_point(1, "1"), same_point(1, twin))
one.a = 4
print(same_points([one], [twin]), same_point(one, twin))


# An exception is itself alone.
class Refused(ValueError):
    pass


def same_error(x: Refused | int, y: ValueError | str) -> bool:
    return x == y


refused = Refused("a")
seen: ValueError = refused
print(same_error(refused, seen), same_error(refused, Refused("a")), same_error(1, "a"))


# An `__eq__` from above that takes anything for equal.
class Always:
    def __init__(self, n: int) -> None:
        self.n = n

    def __eq__(self, other: object) -> bool:
        return True


class Inherits(Always):
    pass


def always(x: Inherits | int, y: str | float) -> bool:
    return x == y


def always_in_lists(xs: list[Inherits], ys: list[str]) -> bool:
    return xs == ys


print(always(Inherits(1), "a"), always(1, "a"), always(1, 1.0), always_in_lists([Inherits(1)], ["a"]))


# Dictionaries of a declared shape, sets and tuples compare by what they hold.
class Row(TypedDict):
    a: int


class Entry(TypedDict):
    a: int


def row_and_dict(x: Row | int, y: dict[str, int] | str) -> bool:
    return x == y


def row_and_entry(x: Row | int, y: Entry | str) -> bool:
    return x == y


def rows_and_dicts(xs: list[Row], ys: list[dict[str, int]]) -> bool:
    return xs == ys


row: Row = {"a": 1}
entry: Entry = {"a": 1}
print(row_and_dict(row, {"a": 1}), row_and_dict(row, {"a": 2}), row_and_dict(1, "a"))
print(row_and_entry(row, entry), rows_and_dicts([row], [{"a": 1}]))


def frozen(x: frozenset[int] | int, y: frozenset[int]) -> bool:
    return x == y


def tuples(x: tuple[int, ...] | tuple[int, int], y: tuple[int, ...] | tuple[int, int]) -> bool:
    return x == y


def sets(x: set[int] | frozenset[int], y: set[int] | frozenset[int]) -> bool:
    return x == y


def lists_of_tuples(xs: list[tuple[int, ...]], ys: list[tuple[int, int]]) -> bool:
    return xs == ys


print(frozen(frozenset({1}), frozenset({1})), frozen(1, frozenset({1})))
print(tuples((1, 2), tuple(range(1, 3))), sets({1}, frozenset({1})), lists_of_tuples([(1, 2)], [(1, 2)]))
held_a: dict[str, tuple[int, ...] | frozenset[int]] = {"a": (1, 2), "b": frozenset({1})}
held_b: dict[str, tuple[int, int] | set[int]] = {"a": (1, 2), "b": {1}}
print(held_a == held_b, held_a["a"] == held_b["a"], held_a["b"] != held_b["b"])


# Named tuples of two types compare field by field, each as its class says.
class Length:
    def __init__(self, size: int) -> None:
        self.size = size


class Metre(Length):
    def __eq__(self, other: object) -> bool:
        return isinstance(other, Length) and self.size == other.size


class Foot(Length):
    pass


class Tall(NamedTuple):
    height: Metre


class Wide(NamedTuple):
    width: Foot


def same_sizes(x: Tall | Wide, y: Tall | Wide) -> bool:
    return x == y


print(same_sizes(Tall(Metre(1)), Wide(Foot(1))), same_sizes(Tall(Metre(1)), Wide(Foot(2))), same_sizes(Wide(Foot(1)), Wide(Foot(1))))


# One generic class at two type arguments.
T = TypeVar("T")


class Box(Generic[T]):
    def __init__(self, n: T) -> None:
        self.n = n

    def __eq__(self, other: object) -> bool:
        return isinstance(other, Box) and self.n == other.n


def boxes(x: Box[int] | int, y: Box[str] | str) -> bool:
    return x == y


def number_boxes(x: Box[int] | int, y: Box[float] | str) -> bool:
    return x == y


print(boxes(Box(1), Box("a")), number_boxes(Box(1), Box(1.0)), number_boxes(1, Box(1.0)), number_boxes(Box(1), "a"))


# An object of a wider type looked for among objects of the classes below it.
class Animal:
    def __init__(self, n: int) -> None:
        self.n = n


class Dog(Animal):
    pass


class Cat(Animal):
    pass


def is_among(x: Animal | int, xs: list[Dog | Cat]) -> bool:
    return x in xs


dog = Dog(1)
print(is_among(dog, [dog]), is_among(3, [dog]), is_among(Dog(1), [dog]), is_among(Cat(1), [dog, Cat(1)]))
