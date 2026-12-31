from abc import ABC, abstractmethod
from collections import deque
from collections.abc import Collection, Iterable, KeysView, Mapping, Sequence
from dataclasses import dataclass
from typing import Protocol


class Base:
    def __init__(self, xs: Iterable[int]) -> None:
        self.xs = xs

    def items(self) -> Iterable[int]:
        return self.xs

    def take(self, ys: Iterable[int]) -> str:
        return f"base {ys} {sum(ys)}"


class Child(Base):
    def __init__(self, ys: Iterable[int]) -> None:
        super().__init__(ys)
        self.n = 1

    def items(self) -> Iterable[int]:
        return {9}

    def take(self, ys: Iterable[int]) -> str:
        return f"child {ys} {max(ys)}"


class Shape(ABC):
    @abstractmethod
    def sides(self) -> Sequence[int]: ...


class Square(Shape):
    def sides(self) -> Sequence[int]:
        return (1, 1, 1, 1)


class Line(Shape):
    def sides(self) -> Sequence[int]:
        return [5]


class Source(Protocol):
    def rows(self) -> Iterable[str]: ...


class File:
    def rows(self) -> Iterable[str]:
        return {"r": 1}.keys()


@dataclass
class Pair:
    xs: Sequence[int]
    ys: Sequence[int] = ()


def show(source: Source) -> None:
    print(source.rows())


def overrides() -> None:
    xs = [1]
    every: list[Base] = [Base(xs), Child((2, 3)), Child(range(3))]
    xs.append(4)
    for b in every:
        print(b.xs, b.items(), b.take([1]), b.take({4}))
    shapes: list[Shape] = [Square(), Line()]
    for s in shapes:
        print(s.sides(), len(s.sides()), s.sides()[0])
    show(File())
    print(
        Pair([1]),
        Pair((1, 2), ys=[2]),
        Pair(range(2)) == Pair(range(2)),
        Pair([1]) == Pair((1,)),
    )


class Bag[T]:
    def __init__(self, items: Iterable[T]) -> None:
        self.items = items

    def first(self) -> T:
        for item in self.items:
            return item
        raise ValueError("empty")

    def listed(self) -> list[T]:
        return list(self.items)


class Table[K, V]:
    def __init__(self, rows: Mapping[K, V]) -> None:
        self.rows = rows

    def get(self, key: K) -> V | None:
        return self.rows.get(key)


def type_parameters() -> None:
    names = {"a": 1}
    bags = [Bag(names), Bag(["x"]), Bag(names.keys()), Bag(("q", "r")), Bag({"s"})]
    names["b"] = 2
    print([(b.items, b.first(), b.listed()) for b in bags])
    print(Bag([1]).first() + 1, Bag((2, 3)).listed(), Bag(range(3)).listed())
    print(Table({"a": 1}).get("a"), Table({1: "x"}).get(2))


class Sack[T]:
    def __init__(self, items: Collection[T]) -> None:
        self.items = items


def numbers(b: bool) -> Iterable[int]:
    if b:
        yield 1


def items_of_type_parameters() -> None:
    held: Collection[int] = Sack([1]).items
    print(held, 1 in held)
    held = Sack({2: "a"}).items
    print(held, 1 in held)
    words = Sack({"a"})
    print(words.items, len(words.items))
    xs: Iterable[int] = numbers(True)
    print(list(xs), list(xs))
    xs = (n for n in [1])
    print(list(xs), list(xs))
    xs = [3]
    print(list(xs), list(xs))
    keys: Collection[int] = {1: 2, 3: 4}.keys()
    print(keys)


class Either[T]:
    def __init__(self, items: list[T] | KeysView[T] | tuple[T, ...]) -> None:
        self.items = items


def union_with_type_parameter() -> None:
    names = {"a": 1}
    print(Either(names.keys()).items)
    print(Either(("q", "r")).items, Either([1]).items)


overrides()
type_parameters()
items_of_type_parameters()
union_with_type_parameter()


class Keys[T]:
    def __init__(self, held: KeysView[T] | None) -> None:
        self.held = held


class Queue[T]:
    def __init__(self, *items: T) -> None:
        self.items: deque[T] | None = deque(items) if items else None


print(Keys({"a": 1}.keys()).held, Keys[int](None).held)
print(Queue(1, 2).items, Queue[str]().items)
