from dataclasses import dataclass
from typing import Any, Callable, Generic, Optional, TypeVar

T = TypeVar("T")

# Descriptions live with the value: stored in fields, containers, globals,
# optional slots, returned from functions, read back out of an Any.


def scale(n: int, by: int = 3) -> int:
    return n * by


def pack(*items: int, **names: int) -> str:
    return f"{items} {names}"


@dataclass
class Task:
    run: Callable[[int], int]
    args: list[int]

    def go(self) -> int:
        return self.run(*self.args)


class Node(Generic[T]):
    def __init__(self, visit: Callable[[T], str]) -> None:
        self.visit = visit

    def walk(self, xs: list[T]) -> str:
        return self.visit(*xs)


def choose(flag: bool) -> Callable[[int], int]:
    if flag:
        return scale
    return lambda n: -n


def maybe(f: Optional[Callable[[int], int]], xs: list[int]) -> Optional[int]:
    if f is None:
        return None
    return f(*xs)


def attempt(f: Callable[[int], int], xs: list[int]) -> str:
    try:
        return str(f(*xs))
    except TypeError as error:
        return f"{type(error).__name__}: {error}"


def show(f: Callable[[int], str], xs: list[int]) -> str:
    return f(*xs)


def forward(f: Callable[[int], int], xs: list[int]) -> str:
    return attempt(f, xs)


def twice(f: Callable[[int], int]) -> Callable[[int], int]:
    return lambda n: f(f(n))


def held(value: Any, xs: list[int]) -> str:
    f: Callable[[int], int] = value
    return attempt(f, xs)


print(Task(scale, [2]).go(), Task(scale, [2, 10]).go())
print(Node[int](lambda n: str(n)).walk([4]))
print(Node[str](str.upper).walk(["ab"]))
print(attempt(choose(True), [4, 5]), attempt(choose(False), [4, 5]))
print(maybe(scale, [1, 1]), maybe(None, [1]))
print(attempt(scale, []), attempt(scale, [1, 2, 3]))
print(show(pack, [1, 2, 3]), show(pack, []))
print(forward(scale, [6, 7]))
print(attempt(twice(scale), [1]), attempt(twice(scale), [1, 2]))
print(held(scale, [5, 5]), held(scale, []))
print(attempt(abs, [-3]))

counts = {"n": 0}


def bump(by: int = 1) -> int:
    counts["n"] += by
    return counts["n"]


for args in [[1], [5]]:
    print(attempt(bump, args))
empty: list[int] = []
print(attempt(bump, empty), counts)


class Counter:
    def __init__(self) -> None:
        self.total = 0
        self.hook: Callable[[int], int] = self.add

    def add(self, n: int, times: int = 1) -> int:
        self.total += n * times
        return self.total

    def fire(self, xs: list[int]) -> str:
        return attempt(self.hook, xs) + " " + str(self.hook(*xs))


c = Counter()
print(c.fire([2, 3]), c.total)
