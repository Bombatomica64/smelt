"""The attributes and methods of a generic class that a test finds in an object."""

from dataclasses import dataclass
from typing import Any


class Box[T]:
    def __init__(self, n: T, more: list[T]) -> None:
        self.n = n
        self.more = more

    def __eq__(self, other: object) -> bool:
        return isinstance(other, Box) and self.n == other.n

    def put(self, v: T) -> None:
        self.more.append(v)


a = Box(1, [2])
b = Box("a", ["b"])
c: object = Box(1, [3])
print(a == b, a == c, b == c, a != b)
things: list[object] = [a, b, c, 1.5]
for t in things:
    if isinstance(t, Box):
        print(t.n, t.more, len(t.more), t == a)
    else:
        print("no", t)


@dataclass
class Pair[A, B]:
    left: A
    right: B


@dataclass
class Node[T]:
    value: T
    next: "Node[T] | None" = None


def total(x: Any) -> int:
    if isinstance(x, Node):
        rest = total(x.next)
        return x.value + rest
    return 0


def sides(x: object) -> list[object]:
    match x:
        case Pair(left, right):
            return [left, right]
        case Node(value=v):
            return [v]
        case _:
            return []


print(total(Node(1, Node(2))))
print(sides(Pair(1, "b")), sides(Node(2.5)), sides(None))
n: object = Node(1)
if isinstance(n, Node):
    n.value = 5
    print(n)


def shown(x: object) -> str:
    """A method and an attribute, where no type argument is known."""
    return f"{x.n} {x.more!r}" if isinstance(x, Box) else "other"


print(shown(Box("a", [])), shown(3))
