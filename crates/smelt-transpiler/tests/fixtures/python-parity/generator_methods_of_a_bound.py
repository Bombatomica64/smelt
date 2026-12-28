from collections.abc import Iterator
from typing import Protocol


class Walks(Protocol):
    def walk(self, limit: int) -> Iterator[int]: ...


class Up:
    def walk(self, limit: int) -> Iterator[int]:
        yield from range(limit)


class Node[T]:
    def __init__(self, value: T) -> None:
        self.value = value

    def each(self) -> Iterator[T]:
        yield self.value


class Pair[T](Node[T]):
    def each(self) -> Iterator[T]:
        yield self.value
        yield self.value


def longest[T: Walks](items: list[T]) -> T:
    return max(items, key=lambda item: len(list(item.walk(3))))


def first[N: Node[int]](item: N) -> tuple[N, list[int]]:
    return item, list(item.each())


print(next(longest([Up()]).walk(2)))
print(first(Pair(4))[1], first(Node(5))[1])
