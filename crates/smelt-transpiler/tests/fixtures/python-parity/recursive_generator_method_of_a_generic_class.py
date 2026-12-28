from __future__ import annotations
from dataclasses import dataclass, field
from typing import Generic, TypeVar, Iterator, Callable

T = TypeVar("T")
U = TypeVar("U")


@dataclass
class Node(Generic[T]):
    value: T
    kids: list[Node[T]] = field(default_factory=list)

    def walk(self) -> Iterator[T]:
        yield self.value
        for kid in self.kids:
            yield from kid.walk()

    def map(self, f: Callable[[T], U]) -> Node[U]:
        return Node(f(self.value), [k.map(f) for k in self.kids])


tree = Node(1, [Node(2), Node(3, [Node(4)])])
print(list(tree.walk()), sum(tree.map(lambda x: x * 2).walk()))
