from collections.abc import Callable
from dataclasses import dataclass


class Anything:
    def __eq__(self, other: object) -> bool:
        return True


# The `__eq__` of a dataclass hides the one above it.
@dataclass
class Counted(Anything):
    count: int


def counted(one: Counted | int, other: str | float) -> bool:
    return one == other


def of_any_type(one: object, other: object) -> bool:
    return one == other


print(counted(Counted(1), "a"), counted(1, 1.0), counted(1, "a"))
print(of_any_type(Counted(1), "a"), of_any_type(Anything(), "a"), of_any_type("a", Anything()))


# One that takes only related classes for equal.
class Named:
    def __init__(self, name: str) -> None:
        self.name = name

    def __eq__(self, other: object) -> bool:
        return isinstance(other, Named) and self.name == other.name


class Cat(Named):
    pass


class Dog(Named):
    pass


def base_and_below(one: Named | int, other: Cat | str) -> bool:
    return one == other


def siblings(one: Cat | int, other: Dog | str) -> bool:
    return one == other


def lists_of_siblings(ones: list[Cat], others: list[Dog]) -> bool:
    return ones == others


print(base_and_below(Named("a"), Cat("a")), base_and_below(Named("a"), Cat("b")), base_and_below(Named("a"), "a"))
print(siblings(Cat("a"), Dog("a")), siblings(Cat("a"), Dog("b")), siblings(1, Dog("a")), siblings(Cat("a"), "a"))
print(lists_of_siblings([Cat("a")], [Dog("a")]), lists_of_siblings([Cat("a")], [Dog("b")]))


# A function asks the class, too.
class Quiet:
    pass


def twice(number: int) -> int:
    return number * 2


def with_function(one: Anything | int, other: Callable[[int], int] | str) -> bool:
    return one == other


def quiet_or_function(one: Quiet | Callable[[int], int], other: Quiet | Callable[[int], int]) -> bool:
    return one == other


quiet = Quiet()
print(with_function(Anything(), twice), with_function(1, twice))
print(quiet_or_function(quiet, twice), quiet_or_function(quiet, quiet), quiet_or_function(Quiet(), quiet), quiet_or_function(twice, twice))
