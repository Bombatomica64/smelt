from typing import Any, Generic, TypeVar

T = TypeVar("T")


class Node:
    def __init__(self, key: int, kids: "list[Node]") -> None:
        self.key = key
        self.kids = kids

    def __eq__(self, other: object) -> bool:
        if type(other) is not type(self):
            return False
        assert isinstance(other, Node)
        return self.key == other.key and self.kids == other.kids

    def __ne__(self, other: object) -> bool:
        return not self == other


class Leaf(Node):
    def __init__(self, key: int) -> None:
        super().__init__(key, [])


class Box(Generic[T]):
    def __init__(self, item: T) -> None:
        self.item = item

    def __eq__(self, other: object) -> bool:
        if not isinstance(other, Box):
            return NotImplemented
        return self.item == other.item


class Vec:
    def __init__(self, x: int) -> None:
        self.x = x

    def __eq__(self, other: Any) -> bool:
        if self.__class__ != other.__class__:
            return False
        return self.x == other.x


t, u = Node(1, [Leaf(2)]), Node(1, [Leaf(2)])
print(t == u, t != u, t == Node(1, []), Leaf(1) == Node(1, []), Leaf(1) == Leaf(1))
print(Box(1) == Box(1), Box("a") == Box("b"), Box(Vec(1)) == Box(Vec(1)))
print(Vec(1) == Vec(1), Vec(1) == Vec(2))
