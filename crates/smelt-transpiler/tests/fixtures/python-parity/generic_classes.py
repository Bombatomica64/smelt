"""Classes with type parameters: what a value's type says about them."""

from dataclasses import dataclass
from typing import Callable, Generic, TypeVar

T = TypeVar("T")
U = TypeVar("U")
K = TypeVar("K")


class Box(Generic[T]):
    def __init__(self, value: T) -> None:
        self.value = value

    def get(self) -> T:
        return self.value

    def kind(self) -> str:
        held = self.value
        if isinstance(held, int):
            return "int " + str(held + 1)
        if isinstance(held, str):
            return "str " + held.upper()
        return "other"

    def __repr__(self) -> str:
        return f"Box({self.value!r})"


class Named(Box[T]):
    def __init__(self, value: T, name: str) -> None:
        super().__init__(value)
        self.name = name


class Ints(Box[int]):
    def twice(self) -> int:
        return self.value * 2


class Lists(Box[list[T]]):
    def first(self) -> T:
        return self.value[0]


class Words(Lists[str]):
    pass


class Seq(Generic[T]):
    def __init__(self, items: list[T]) -> None:
        self.items = items

    def map(self, change: Callable[[T], U]) -> "Seq[U]":
        return Seq([change(item) for item in self.items])

    def fold(self, start: U, join: Callable[[U, T], U]) -> U:
        for item in self.items:
            start = join(start, item)
        return start

    @property
    def head(self) -> T:
        return self.items[0]

    @classmethod
    def of(cls, item: T) -> "Seq[T]":
        return cls([item])

    @staticmethod
    def pair(item: U) -> "Seq[U]":
        return Seq([item, item])


class Stack(Generic[T]):
    def __init__(self) -> None:
        self.items: list[T] = []

    def push(self, item: T) -> "Stack[T]":
        self.items.append(item)
        return self

    def pop(self) -> T | None:
        return self.items.pop() if self.items else None


class Cache(Generic[K, T]):
    def __init__(self) -> None:
        self.data: dict[K, T] = {}

    def put(self, key: K, item: T) -> None:
        self.data[key] = item

    def find(self, key: K, default: T) -> T:
        return self.data.get(key, default)


class Holder:
    def __init__(self, start: str) -> None:
        self.count = Box(3)
        self.name = Box(value=start)
        self.ratio = Box[float](1.5)
        self.nested = Box(Box(start))


@dataclass
class Item(Generic[T]):
    value: T
    n: int = 0


@dataclass
class Pair[A, B]:
    left: A
    right: B

    def swapped(self) -> "Pair[B, A]":
        return Pair(self.right, self.left)


def unwrap(box: Box[T]) -> T:
    return box.value


def wrap(item: T) -> Box[T]:
    return Box(item)


def describe(box: Box[int]) -> str:
    if isinstance(box, Named):
        return box.name + str(box.value + 1)
    if isinstance(box, Ints):
        return "ints " + str(box.twice())
    return "box " + str(box.get())


def shape(box: Box[int]) -> str:
    match box:
        case Named(name=name):
            return name
        case Ints():
            return "ints"
        case _:
            return "box"


def grow(box: Box[list[str]]) -> int:
    box.value.append("z")
    return len(box.get())


def peek(source: Box[int] | Seq[str]) -> str:
    if isinstance(source, Box):
        return str(source.get() + 1)
    return source.head.upper()


def text(n: int) -> str:
    return "n" + str(n)


def add(a: int, b: int) -> int:
    return a + b


def absent(items: list[T]) -> T | None:
    found: T | None = None
    if items:
        found = items[0]
    return found


# What a construction says, and what a slot says of one.
print(Box(3).value + 1, Box("a").get().upper(), Box(1.5).kind(), Box(4).kind(), Box("q").kind())
named: Box[str] = Box("n")
print(named.get().upper(), Box(Box([1])), [Box("a")], Box(None))

# A class seen through its subclasses.
words = Words(["x", "y"])
print(Ints(4).value + 1, Named("a", "n").get().upper(), words.first().upper(), grow(words), words.value)
print(describe(Box(1)), describe(Named(3, "n")), describe(Ints(4)))
print(shape(Box(1)), shape(Named(3, "k")), shape(Ints(4)))
print(unwrap(Box(3)) + 1, unwrap(Ints(4)) + 1, wrap("w").get().upper())

# Methods with type parameters of their own.
seq = Seq([1, 2, 3])
print(seq.map(text).items, seq.fold(0, add), seq.head + 1)
print(Seq.of("a").head.upper(), Seq.pair(2.5).items, seq.of(3).head + 1)
print(peek(Box(1)), peek(Seq(["b"])))

# A class nothing but its slot or its brackets says the arguments of.
ints: Stack[int] = Stack()
ints.push(1).push(2)
print(ints.pop(), ints.pop(), ints.pop())
print(Stack[str]().push("s").pop())
cache: Cache[str, int] = Cache()
cache.put("a", 1)
print(cache.find("a", 0) + 1, cache.find("b", 9), cache.data)

# Fields and aliases.
holder = Holder("s")
same = holder.count
same.value += 1
print(holder.count.value, holder.name.get().upper(), holder.ratio.value * 2, holder.nested.value.value)
print(Item(3), Item("a", n=2), Item([1]).value[0] + 1, Pair(1, "x").swapped())
empty: list[int] = []
print(absent(empty) is None, absent([5]))
