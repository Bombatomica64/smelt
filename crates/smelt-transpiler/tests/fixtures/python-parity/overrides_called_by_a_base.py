from __future__ import annotations

from typing import Self


class Node:
    def __init__(self, name: str) -> None:
        self.name = name
        self.below: list[Node] = []

    def child(self, name: str) -> Node | None:
        return Node(name) if name else None

    def grow(self, name: str) -> str:
        made = self.child(name)
        if made is None:
            return "nothing"
        self.below.append(made)
        return made.show()

    def all(self) -> list[Node]:
        return self.below

    def names(self) -> str:
        return ",".join(n.show() for n in self.all())

    def label(self, value: int) -> str:
        return "n" + str(value)

    def tagged(self) -> str:
        return self.label(3)

    def itself(self) -> Node:
        return self

    def again(self) -> Node:
        return self.itself()

    def show(self) -> str:
        return "node " + self.name

    @property
    def me(self) -> Self:
        return self


class Leaf(Node):
    def child(self, name: str) -> Leaf:
        return Leaf(name + "!")

    def label(self, value: int | str) -> str:
        return "leaf " + str(value)

    def show(self) -> str:
        return "leaf " + self.name

    def only_leaf(self) -> int:
        return len(self.name)


class Twig(Leaf):
    def show(self) -> str:
        return "twig of " + super().show()

    def grow(self, name: str) -> str:
        return "twig " + super().grow(name)


def run(node: Node) -> None:
    print(node.grow("a"), node.grow(""), node.names(), node.tagged())
    same = node.again()
    print(same is node, same.show())


run(Node("x"))
run(Leaf("y"))
run(Twig("z"))
print(Leaf("four").me.only_leaf(), Twig("abcde").me.only_leaf())
