from collections.abc import Callable, Iterable, Mapping, Sequence
from typing import Protocol, TypeVar

type Pair[T] = tuple[T, T]
N = TypeVar("N", int, float)
STEP = 10


def step() -> int:
    return STEP


class Animal:
    def say(self) -> str:
        return "..."


A = TypeVar("A", bound=Animal)


class Loud(Protocol):
    def shout(self) -> str: ...


def total(xs: Iterable[int]) -> int:
    n = step()
    for x in xs:
        n += x
    return n


def firsts(ps: Iterable[Pair[int]]) -> list[int]:
    return [p[0] for p in ps]


def count(m: Mapping[str, Sequence[int]]) -> int:
    return sum(len(v) for v in m.values()) + total([1])


def twice(x: N) -> N:
    return x + x


def noise(a: A) -> tuple[A, str]:
    return a, a.say()


def shout[L: Loud](x: L) -> L:
    print(x.shout())
    return x


def make[T](kind: type[T], n: int) -> list[T]:
    return [kind() for _ in range(n)]


def pick[T](xs: Sequence[T], at: int | Callable[[T], bool]) -> T | None:
    if isinstance(at, int):
        return xs[at]
    for x in xs:
        if at(x):
            return x
    return None
