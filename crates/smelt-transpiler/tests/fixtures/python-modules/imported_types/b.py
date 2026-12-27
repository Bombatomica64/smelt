from collections.abc import Iterable

from a import Tree


class Node:
    def __init__(self, name: str) -> None:
        self.name = name


def build(names: Iterable[str]) -> Tree:
    t = Tree()
    t.add_all(Node(n) for n in names)
    return t
