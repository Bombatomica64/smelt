from __future__ import annotations

from typing import TYPE_CHECKING

if TYPE_CHECKING:
    from tree import Leaf as Item
    from tree import Node


def describe(node: Node) -> str:
    items: list[Item] = node.children
    return node.name + ":" + ",".join(str(item.value) for item in items)


def make_leaf(value: int) -> Item:
    from tree import Leaf

    return Leaf(value)
