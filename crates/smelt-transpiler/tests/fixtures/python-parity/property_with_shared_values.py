class Node:
    def __init__(self, name: str, items: list[int]) -> None:
        self.name = name
        self.items = items
        self.count = 0

    def add(self, value: int) -> "Node":
        self.items.append(value)
        self.count += 1
        return self


class Watched(Node):
    def __init__(self, name: str) -> None:
        self._count = 100
        self._items: list[int] = [9]
        super().__init__(name, [])

    @property
    def count(self) -> int:
        return self._count

    @count.setter
    def count(self, value: int) -> None:
        if value < 0:
            raise ValueError("negative")
        self._count = value

    @property
    def items(self) -> list[int]:
        return self._items

    @items.setter
    def items(self, value: list[int]) -> None:
        self._items = self._items + value


class Quiet(Watched):
    @property
    def count(self) -> int:
        return super().count + 1000

    @count.setter
    def count(self, value: int) -> None:
        self._count = value * 2


def fill(node: Node) -> str:
    node.add(1).add(2)
    try:
        node.count = -5
    except ValueError as error:
        print("error", error)
    node.items[0] += 5
    first, *rest = node.items
    return f"{node.name} {node.count} {node.items} {first} {rest}"


print(fill(Node("n", [])))
print(fill(Watched("w")))
print(fill(Quiet("q")))
