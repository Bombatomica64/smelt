from typing import Generic, TypeVar

T = TypeVar("T")


class Stack(Generic[T]):
    def __init__(self, item: T) -> None:
        self.item = item


class Ints(Stack[int]):
    def __repr__(self) -> str:
        return f"Ints({self.item})"


class Pair[A, B](Stack[A]):
    def __init__(self, item: A, other: B) -> None:
        super().__init__(item)
        self.other = other

    def __repr__(self) -> str:
        return f"Pair({self.item}, {self.other})"


class Dog:
    def __init__(self, name: str) -> None:
        self.name = name


class Kennel[D: Dog](Stack[D]):
    def label(self) -> str:
        return self.item.name


one: Stack[int] = Ints(3)
print(one)
several: list[Stack[int]] = [Ints(1), Ints(2), Pair(5, "x")]
print(several)
kennel: Kennel[Dog] = Kennel(Dog("rex"))
base: Stack[Dog] = kennel
print(kennel.label(), base.item.name)
held: list[object] = [one, several[2], kennel]
print(held[:2], len(held), isinstance(held[2], Stack), isinstance(held[2], Kennel))
