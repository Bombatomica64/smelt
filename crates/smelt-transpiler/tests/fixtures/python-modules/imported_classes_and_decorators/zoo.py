from collections.abc import Iterable
from typing import Generic, TypeVar, overload


class Animal:
    def say(self) -> str:
        return "..."


A = TypeVar("A", bound=Animal)


class Cage(Generic[A]):
    def __init__(self, animal: A) -> None:
        self.animal = animal

    def noise(self) -> str:
        return self.animal.say()

    def swap(self, other: "Cage[A]") -> A:
        return other.animal


class Bag[T]:
    def __init__(self) -> None:
        self.items: list[T] = []

    def extend(self, xs: Iterable[T]) -> "Bag[T]":
        for x in xs:
            self.items.append(x)
        return self

    @overload
    def at(self, i: int) -> T: ...
    @overload
    def at(self, i: str) -> str: ...
    def at(self, i: int | str) -> T | str:
        return self.items[i] if isinstance(i, int) else i


@overload
def conv(x: int) -> str: ...
@overload
def conv(x: str) -> int: ...
def conv(x: int | str) -> int | str:
    return str(x) if isinstance(x, int) else len(x)
