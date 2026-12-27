"""A function generic on its own, returned as a protocol and only called."""

from typing import Protocol


class Same(Protocol):
    def __call__[T](self, value: T) -> T: ...


def same[T](value: T) -> T:
    return value


def make() -> Same:
    return same


held = make()
print(held(1) + 1, held("a").upper())
