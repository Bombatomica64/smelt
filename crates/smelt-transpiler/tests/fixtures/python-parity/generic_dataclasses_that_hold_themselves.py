"""`==` of generic dataclasses that hold instances of themselves."""

from __future__ import annotations
from dataclasses import dataclass, field
from typing import Generic, Optional, TypeVar

K = TypeVar("K")
V = TypeVar("V")


@dataclass
class Room(Generic[K]):
    name: K
    doors: list[Door[K]] = field(default_factory=list)


@dataclass
class Door(Generic[V]):
    marks: list[V]
    to: Optional[Room[V]] = None


@dataclass
class Tree(Generic[K]):
    value: K
    kids: list[Tree[K]] = field(default_factory=list)


left = Room("a", [Door(["x"], Room("b"))])
right = Room("a", [Door(["x"], Room("b"))])
other = Room("a", [Door(["y"], Room("b"))])
print(left == right, left == other, left != other)
one = Tree(1, [Tree(2), Tree(3, [Tree(4)])])
two = Tree(1, [Tree(2), Tree(3, [Tree(4)])])
print(one == two, one == Tree(1), one.kids[1] in two.kids, two.kids.index(Tree(2)))
print(one)


@dataclass
class Shelf(Generic[K]):
    owner: K
    named: dict[str, Shelf[K]] = field(default_factory=dict)
    pair: tuple[K, list[Shelf[K]]] | None = None


@dataclass
class Node(Generic[K]):
    value: K
    up: Optional[Node[K]] = None
    seen: int = field(default=0, compare=False)


low = Shelf(1, {"a": Shelf(2)}, (3, [Shelf(4)]))
same = Shelf(1, {"a": Shelf(2)}, (3, [Shelf(4)]))
print(low == same, low == Shelf(1), low in [same])
n = Node("n", Node("m"), 4)
m = Node("n", Node("m"), 5)
n.seen += 1
print(n == m, n == Node("n"), n is m)
