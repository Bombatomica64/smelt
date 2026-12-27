"""`==` of generic classes: by identity, or by the fields of a dataclass."""

from dataclasses import dataclass
from typing import Generic, TypeVar

T = TypeVar("T")


class Plain(Generic[T]):
    def __init__(self, v: T) -> None:
        self.v = v


@dataclass
class Data(Generic[T]):
    v: T
    n: int = 0


@dataclass
class Shared(Generic[T]):
    v: T
    n: int = 0


def bump(shared: Shared[T]) -> None:
    shared.n += 1


plain = Plain(1)
nan = float("nan")
other_nan = float("nan")
print(plain == Plain(1), plain == plain, plain != Plain(1))
print(Data(1) == Data(1), Data(1) == Data(2), Data(1) == Data(1, 1), Data(1) != Data(1), Data(1) == Data(1.0))
print(Data(1.0) == Data(1.0), Data[float](1.0) == Data(2.0), Data(nan) == Data(other_nan))
print(Data([1, 2]) == Data([1, 2]), Data([1]) == Data([2]), Data([1.0]) == Data([1.0]))
print(Data(plain) == Data(plain), Data(plain) == Data(Plain(1)), Data(Data("x")) == Data(Data("x")))

# One a function writes through is still compared by its fields.
first = Shared([1.5])
alias = first
bump(alias)
print(first.n, first == Shared([1.5]), first == Shared([1.5], 1), first == alias)

# Where equality is asked by a container.
items = [Data(1), Data(2)]
print(Data(2) in items, items.index(Data(2)), items == [Data(1), Data(2)])
