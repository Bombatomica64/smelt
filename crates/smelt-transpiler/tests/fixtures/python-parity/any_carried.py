"""Generic code that carries values of no static type."""

from typing import Any, Generic, TypeVar

T = TypeVar("T")
K = TypeVar("K")
V = TypeVar("V")


class Stack(Generic[T]):
    def __init__(self, first: T) -> None:
        self.items: list[T] = [first]

    def push(self, item: T) -> None:
        self.items.append(item)

    def pop(self) -> T:
        return self.items.pop()


def unique(items: list[T]) -> list[T]:
    kept: list[T] = []
    for item in items:
        if item not in kept:
            kept.append(item)
    return kept


def either(value: T | None, fallback: T) -> T:
    return value if value is not None else fallback


def doubled(value: T, twice: bool) -> T | list[T]:
    return [value, value] if twice else value


def swapped(pair: tuple[K, V]) -> tuple[V, K]:
    return pair[1], pair[0]


def add(left: int, right: int) -> int:
    return left + right


def carried() -> None:
    whole: Any = 3
    real: Any = 3.0
    flag: Any = True
    shared: Any = [1]
    function: Any = add
    stack: Stack[Any] = Stack(whole)
    for item in (real, flag, shared, function):
        stack.push(item)
    print(stack.pop() is function)
    top = stack.pop()
    print(top is shared, top, stack.pop(), stack.pop(), stack.pop())
    kept = unique([whole, real, flag, shared, "x", None, shared])
    print(kept, kept[2] is shared)
    absent: Any = None
    print(either(real, whole), either(absent, flag))
    print(doubled(real, True), doubled(flag, False))
    pair: tuple[Any, int] = (flag, 4)
    print(swapped(pair))


carried()
