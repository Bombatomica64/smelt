"""Classes that hold themselves at a larger type argument each time."""

from __future__ import annotations

from typing import Generic, Optional, TypeVar

T = TypeVar("T")
K = TypeVar("K")


def build() -> Tree[int]:
    # A class used before it is declared.
    return Tree(1, [Tree([2]), Tree([3, 4])])


def first(items: list[T]) -> T:
    return items[0]


class Nest(Generic[T]):
    def __init__(self, value: T, under: Optional[Nest[list[T]]] = None) -> None:
        self.value = value
        self.under = under


class Tree(Generic[T]):
    def __init__(self, value: T, children: list[Tree[list[T]]] | None = None) -> None:
        self.value = value
        self.children = children or []

    def size(self) -> int:
        return 1 + sum(child.size() for child in self.children)

    def __repr__(self) -> str:
        return f"Tree({self.value!r}, {self.children!r})"


class Tower(Generic[T]):
    count = 0

    def __init__(self, value: T) -> None:
        self.value = value
        self.up: Optional[Tower[list[T]]] = None
        Tower.count += 1

    @staticmethod
    def of(value: T) -> Tower[T]:
        return Tower(value)

    @classmethod
    def twice(cls, value: T) -> Tower[list[T]]:
        return Tower([value, value])

    @staticmethod
    def last(items: list[T]) -> T:
        return items[-1]

    def raise_up(self) -> Tower[list[T]]:
        self.up = Tower([self.value])
        return self.up

    def get(self) -> T:
        return first([self.value])


class Named(Tower[str]):
    def shout(self) -> str:
        return self.value.upper()


# Two classes that hold each other.
class Left(Generic[T]):
    def __init__(self, value: T, right: Optional[Right[list[T]]] = None) -> None:
        self.value = value
        self.right = right


class Right(Generic[K]):
    def __init__(self, item: K, left: Optional[Left[K]] = None) -> None:
        self.item = item
        self.left = left


# A class whose method answers a larger instance holds none.
class Seq(Generic[T]):
    def __init__(self, items: list[T]) -> None:
        self.items = items

    def chunk(self) -> Seq[list[T]]:
        return Seq([self.items])

    def first(self) -> T:
        return self.items[0]


nest: Nest[str] = Nest("a")
print(nest.value.upper(), nest.under is None)
nest.under = Nest(["b", "c"])
if nest.under is not None:
    print(len(nest.under.value), nest.under.value[0].upper(), nest.under.under is None)

tree = build()
print(tree, tree.size(), [len(child.value) for child in tree.children])
for child in tree.children:
    child.value.append(9)
print(tree.children[0].value, tree.value + 1)
by_name = {"t": tree}
print(by_name["t"].children[1].value[0] + 10)

tower = Tower.of(5)
raised = tower.raise_up()
raised.value.append(6)
print(tower.get() + 1, raised.get(), tower.up is raised, Tower.count)
print(Tower.twice("a").value, Tower.last(["x", "y"]).upper(), Tower.last([1, 2]) + 1)
named = Named("n")
print(named.shout(), isinstance(named, Tower), named.raise_up().value)
number: Tower[int] = Tower(7)
total: int = number.value
print(total // 2, number.value > 3, number.value == 7)

pair = Left(1, Right([2, 3], Left([4])))
right = pair.right
if right is not None:
    print(right.item[1] * 2, sum(right.item), pair.value + 1)
    if right.left is not None:
        print(right.left.value + [5])

seq = Seq([1, 2, 3])
print(seq.first() + 1, len(seq.chunk().first()), seq.chunk().chunk().first()[0][1])
