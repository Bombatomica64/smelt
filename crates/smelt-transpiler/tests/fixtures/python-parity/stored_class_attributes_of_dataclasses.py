from dataclasses import dataclass
from typing import ClassVar


@dataclass
class Point:
    x: int
    scale: ClassVar[int] = 2

    def scaled(self) -> int:
        return self.x * self.scale


@dataclass
class Far(Point):
    scale: ClassVar[int] = 100


p, q = Point(3), Point(4)
Point.scale = 5
print(p.scaled(), q.scaled(), Point.scale, p, q)


class Failure(Exception):
    code = 1

    def text(self) -> str:
        return f"{self.code} {self}"


class Late(Failure):
    code = 2


Failure.code = 7
failures: list[Failure] = [Failure("a"), Late("b")]
for error in failures:
    try:
        raise error
    except Failure as caught:
        print(caught.text(), caught.code)
Late.code = 8
own = Late("c")
print(own.text())
own.code = 9
print(own.text(), Late.code)


class Node:
    root: "Node | None" = None

    def __init__(self, name: str) -> None:
        self.name = name


def root_name(node: Node) -> str:
    return node.root.name if node.root is not None else "none"


Node.root = Node("top")
low = Node("low")
print(root_name(low))
low.root = None
print(low.root is None, Node.root is None)
low.root = Node("mine")
print(root_name(low), Node("x").root is None)
