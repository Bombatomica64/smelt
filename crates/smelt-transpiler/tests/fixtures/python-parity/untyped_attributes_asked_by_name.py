"""Attributes that any value may be asked for, in place and by `getattr`, `hasattr` and `setattr`."""

from dataclasses import dataclass, field
from enum import Enum
from typing import Any


class Color(Enum):
    RED = 1
    BLUE = 2


@dataclass
class Leaf:
    n: int
    names: list[str] = field(default_factory=list)


@dataclass
class Tree:
    left: Leaf
    right: Any = None

    def total(self, more: int = 0) -> int:
        return self.left.n + more


def deep(t: Any) -> None:
    print(t.left.n, t.right)
    t.left.n += 5
    t.right = Leaf(7)
    print(t.right.n, t.left)
    read = t.total
    print(read(1), t.total(more=2) if False else t.total(2))
    t.left.names.append("z")
    print(len(t.left.names), t.left.names[0])
    t.left, t.right = t.right, t.left
    print(t)


def missing(v: Any) -> None:
    try:
        print(v.n)
    except AttributeError as error:
        print(error)
    try:
        v.n = 1
    except AttributeError as error:
        print(error)


def named(v: Any) -> None:
    print(getattr(v, "n", "none"), hasattr(v, "n"), hasattr(v, "total"))


deep(Tree(Leaf(1)))
for value in (None, 3, "s", [1], {"n": 1}, 1.5, (1,)):
    missing(value)
    named(value)
named(Leaf(3))
named(Tree(Leaf(2)))
c: Any = Color.RED
print(c.value, c.name, c)
leaf = Leaf(1)
setattr(leaf, "n", 8)
print(getattr(leaf, "n"), leaf.n, getattr(leaf, "nope", 0))
objects: dict[str, Any] = {"a": Leaf(4), "b": Tree(Leaf(5))}
objects["a"].n = 6
objects["a"].n *= 2
print(objects["a"].n, objects["b"].left.n)
print(sorted([Leaf(3), Leaf(1)], key=lambda one: getattr(one, "n")))
