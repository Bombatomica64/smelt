"""Generator methods called through each kind of receiver."""

from abc import ABC, abstractmethod
from collections.abc import Callable, Iterator
from typing import Any, Protocol


class Walks(Protocol):
    def walk(self, limit: int) -> Iterator[int]: ...


class Base(ABC):
    @abstractmethod
    def walk(self, limit: int) -> Iterator[int]: ...

    def twice(self, limit: int) -> Iterator[int]:
        yield from self.walk(limit)
        yield from self.walk(limit)


class Up(Base):
    def walk(self, limit: int) -> Iterator[int]:
        if limit > 3:
            raise ValueError("too far")
        yield from range(limit)


class Down(Base):
    def walk(self, limit: int) -> Iterator[int]:
        while limit:
            limit -= 1
            yield limit


class Alone:
    def walk(self, limit: int) -> Iterator[int]:
        yield limit
        raise KeyError("alone")


def bounded[T: Base](item: T) -> list[int]:
    return list(item.walk(2))


def by_protocol(item: Walks) -> list[int]:
    return list(item.walk(2))


def by_union(item: Up | Down) -> list[int]:
    return list(item.walk(2))


def dynamic(item: Any) -> None:
    print(list(item.walk(2)), next(item.walk(3)))


def called(walk: Callable[[int], Iterator[int]]) -> list[int]:
    return list(walk(3))


def main() -> None:
    items: list[Base] = [Up(), Down()]
    for item in items:
        print(list(item.walk(3)), list(item.twice(1)), called(item.walk))
    print(bounded(Up()), by_protocol(Down()), by_union(Up()), by_union(Down()))
    dynamic(Up())
    dynamic(Down())
    walk = Up().walk
    late = walk(9)
    print("not yet")
    try:
        next(late)
    except ValueError as error:
        print("raised", error)
    try:
        by_protocol(Alone())
    except KeyError as error:
        print("raised", error)
    try:
        for found in Alone().walk(4):
            print(found)
    except KeyError as error:
        print("raised", error)


main()
