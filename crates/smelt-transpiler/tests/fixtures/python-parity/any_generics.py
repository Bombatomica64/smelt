"""Generic functions called with values of no static type."""

from collections.abc import Callable
from typing import Any, TypeVar

T = TypeVar("T")
U = TypeVar("U")


def first(items: list[T]) -> T:
    return items[0]


def same(value: T) -> T:
    return value


def mapped(function: Callable[[T], U], items: list[T]) -> list[U]:
    return [function(item) for item in items]


def boxed(value: T) -> Any:
    return value


def describe(value: Any) -> str:
    return f"<{value}>"


def instantiated() -> None:
    mixed: list[Any] = [3, 3.0, True, "x", None, [1]]
    print(first(mixed), same(mixed[1]), same(mixed[2]), first([4, 5]))
    print(mapped(describe, mixed), mapped(same, mixed))
    print(boxed(3), boxed(3.0), boxed([1, 2]), boxed("a") == "a", boxed(True))
    whole: Any = 1
    print(same(whole) + 1, first([whole, 2.5]) == 1.0)


instantiated()
