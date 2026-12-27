"""One declaration for each kind of generic definition."""

from collections.abc import Callable, Iterator
from dataclasses import dataclass
from typing import Generic, NamedTuple, ParamSpec, Protocol, TypeVar, overload

T = TypeVar("T")
K = TypeVar("K", int, str)
P = ParamSpec("P")

type Pairs[A, B] = list[tuple[A, B]]


class Named(Protocol):
    name: str

    def hello(self) -> str: ...


class Dog:
    def __init__(self, name: str) -> None:
        self.name = name
        self.tricks = ["sit"]

    def hello(self) -> str:
        return "wuff " + self.name


class Stack(Generic[T]):
    def __init__(self) -> None:
        self.items: list[T] = []

    def push(self, item: T) -> None:
        self.items.append(item)

    def top(self) -> T:
        return self.items[-1]

    def pairs[U](self, other: U) -> list[tuple[T, U]]:
        return [(item, other) for item in self.items]

    @property
    def size(self) -> int:
        return len(self.items)


class Kennel[D: Dog](Stack[D]):
    def names(self) -> set[str]:
        return {dog.name for dog in self.items}


@dataclass
class Box[V]:
    value: V
    label: str = "box"


class Point(NamedTuple):
    x: int
    y: int


def first(xs: list[T]) -> T:
    return xs[0]


def greet[A: Named](a: A) -> A:
    print(a.hello())
    return a


def low[N: (int, str)](a: N, b: N) -> N:
    return a if a < b else b


def lower(a: K, b: K) -> K:
    return a if a < b else b


def swap[A, B](pairs: Pairs[A, B]) -> Pairs[B, A]:
    return [(b, a) for a, b in pairs]


def traced(f: Callable[P, T]) -> Callable[P, T]:
    def call(*args: P.args, **kwargs: P.kwargs) -> T:
        print("call")
        return f(*args, **kwargs)

    return call


@traced
def area(width: int, height: int = 1) -> int:
    return width * height


def packed[*Ts](*args: *Ts) -> tuple[*Ts]:
    return args


@overload
def twice(x: int) -> int: ...
@overload
def twice(x: str) -> str: ...
def twice(x: int | str) -> int | str:
    return x + x if isinstance(x, int) else x + x


def grouped[A](xs: list[A], key: Callable[[A], str]) -> dict[str, list[A]]:
    out: dict[str, list[A]] = {}
    for x in xs:
        out.setdefault(key(x), []).append(x)
    return out


def counted[A](xs: list[A]) -> Iterator[tuple[int, A]]:
    n = 0
    for x in xs:
        yield n, x
        n += 1


def maker[A](a: A) -> Callable[[], A | None]:
    return lambda: a


total = 0
names = {"a", "b"}
