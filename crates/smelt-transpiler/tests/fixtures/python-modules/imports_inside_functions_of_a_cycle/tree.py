class Leaf:
    def __init__(self, value: int) -> None:
        self.value = value


class Node:
    def __init__(self, name: str, children: list[Leaf]) -> None:
        self.name = name
        self.children = children

    def text(self) -> str:
        from visit import describe

        return describe(self)


def count(node: Node) -> int:
    return len(node.children)


def wrap(value: int) -> Node:
    from visit import make_leaf

    return Node("w", [make_leaf(value)])
