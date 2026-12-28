"""Generic classes given a function type."""

from typing import Callable, Generic, Optional, TypeVar

T = TypeVar("T")


class Emitter(Generic[T]):
    def __init__(self) -> None:
        self.items: list[T] = []

    def add(self, item: T) -> int:
        self.items.append(item)
        return len(self.items)

    def first(self) -> Optional[T]:
        return self.items[0] if self.items else None

    def each(self, run: Callable[[T], None]) -> None:
        for item in self.items:
            run(item)


class Doubling(Emitter[Callable[[int], int]]):
    def run(self, value: int) -> int:
        for item in self.items:
            value = item(value)
        return value


def double(value: int) -> int:
    return value * 2


def main() -> None:
    emitter: Emitter[Callable[[int], int]] = Emitter()
    print(emitter.first() is None)
    print(emitter.add(double), emitter.add(lambda value: value + 1))
    seen: list[int] = []
    emitter.each(lambda item: seen.append(item(20)))
    print(seen)
    first = emitter.first()
    print(first is double, first(4) if first is not None else 0)
    chain = Doubling()
    chain.add(double)
    chain.add(double)
    print(chain.run(3))
    absent: Emitter[Optional[Callable[[int], int]]] = Emitter()
    print(absent.add(None), absent.add(double), absent.items[0] is None, absent.items[1] is double)
    plain: Emitter[int] = Emitter()
    print(plain.add(3), plain.first())


main()
