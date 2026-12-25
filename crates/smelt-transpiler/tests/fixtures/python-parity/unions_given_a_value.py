from __future__ import annotations


class Node:
    def __init__(self, value: int) -> None:
        self.value = value
        self.next: Node | None = None
        self.tags: list[str] | None = None

    def tag(self, name: str) -> None:
        if self.tags is None:
            self.tags = []
        self.tags.append(name)

    def reset(self) -> None:
        self.tags = None

    def both(self) -> str:
        self.tags = ["a"]
        self.reset()
        return repr(self.tags)


def link(head: Node | None, value: int) -> Node:
    node = Node(value)
    if head is None:
        head = node
    else:
        node.next = head
    return node


def walk(head: Node | None) -> list[int]:
    out: list[int] = []
    current = head
    while current is not None:
        out.append(current.value)
        current = current.next
    return out


def alias(a: Node, b: Node) -> str:
    a.tags = ["x"]
    b.tags = None
    return repr(a.tags)


def union(value: int | str) -> str:
    if isinstance(value, int):
        value = str(value + 1)
    return value.upper()


def union_list(value: str | list[str]) -> int:
    if isinstance(value, str):
        value = [value]
    value.append("end")
    return len(value)


first = link(None, 1)
second = link(first, 2)
print(walk(second), walk(None))
first.tag("p")
first.tag("q")
print(first.tags, first.both())
print(alias(first, first), alias(first, second))
print(union(3), union("ab"))
given = ["k"]
print(union_list("a"), union_list(given), given)
other: list[str] | None = None
if other is None:
    other = given
other.append("shared")
print(given, other)
