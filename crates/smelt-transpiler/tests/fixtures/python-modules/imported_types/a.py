from __future__ import annotations

from collections.abc import Iterable
from typing import TYPE_CHECKING

if TYPE_CHECKING:
    from b import Node


class Tree:
    def __init__(self) -> None:
        self.names: list[str] = []

    def add_all(self, nodes: Iterable[Node]) -> int:
        for n in nodes:
            self.names.append(n.name)
        return len(self.names)
