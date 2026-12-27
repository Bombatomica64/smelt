"""Protocols with type parameters: matched at the arguments a slot gives."""

from typing import Generic, Protocol, TypeVar

T = TypeVar("T")
R = TypeVar("R", covariant=True)


class Source(Protocol[R]):
    def get(self) -> R: ...


class Labelled(Source[R], Protocol[R]):
    def label(self) -> str: ...


class Sink(Protocol[T]):
    kept: list[T]

    def put(self, item: T) -> int: ...


class Fixed(Generic[T]):
    def __init__(self, item: T, name: str) -> None:
        self.item = item
        self.name = name

    def get(self) -> T:
        return self.item

    def label(self) -> str:
        return self.name


class Seven:
    def get(self) -> int:
        return 7

    def label(self) -> str:
        return "seven"


class Bag(Generic[T]):
    def __init__(self) -> None:
        self.kept: list[T] = []

    def put(self, item: T) -> int:
        self.kept.append(item)
        return len(self.kept)


def read(source: Source[int]) -> int:
    return source.get() + 1


def show(source: Labelled[str]) -> str:
    return source.label() + source.get().upper()


def store(sink: Sink[str]) -> list[str]:
    print(sink.put("a"), sink.put("b"))
    return sink.kept


print(read(Fixed(3, "f")), read(Seven()), show(Fixed("x", "l:")))
bag: Bag[str] = Bag()
print(store(bag), bag.kept)
