"""An optional callback carrying a type parameter keeps the function generic."""

from typing import Callable, TypeVar

T = TypeVar("T")
U = TypeVar("U")


def first(items: list[T], pred: Callable[[T], bool] | None = None) -> T | None:
    for item in items:
        if pred is None or pred(item):
            return item
    return None


def forwarded(items: list[T], pred: Callable[[T], bool] | None = None) -> T | None:
    return first(items, pred)


def convert(items: list[T], change: Callable[[T], U] | None, other: list[U]) -> list[U]:
    if change is None:
        return other
    return [change(item) for item in items]


def mapped(items: list[T], change: Callable[[T], U] | None) -> list[U]:
    if change is None:
        return []
    return [change(item) for item in items]


def maybe(items: list[T], change: Callable[[T], U] | None = None) -> int:
    if change is None:
        return -1
    return len([change(item) for item in items])


def last_or(items: list[T], other: T | None = None) -> T | None:
    if len(items) == 0:
        return other
    return items[-1]


def found(items: list[T], pred: Callable[[T], bool]) -> T | None:
    result: T | None = None
    for item in items:
        if pred(item):
            result = item
    return result


def picky(value: int) -> bool:
    if value > 2:
        raise ValueError(f"too large: {value}")
    return value == 9


def above_one(value: int) -> bool:
    return value > 1


def above_seven(value: int) -> bool:
    return value > 7


def is_b(text: str) -> bool:
    return text == "b"


def shout(value: int) -> str:
    return str(value) + "!"


def grow(value: int) -> float:
    return value * 1.5


def choose(on: bool, pred: Callable[[int], bool]) -> Callable[[int], bool] | None:
    if on:
        return pred
    return None


def main() -> None:
    print(first([1, 2, 3], above_one), first([1, 2, 3], above_seven))
    print(first(["a", "b"]), first(["a", "b"], None), first(["a", "b"], is_b))
    print(first([2.5], pred=None))
    print(forwarded([1, 2, 3], above_one), forwarded(["x"]))
    print(first([1, 2, 3], choose(True, above_one)), first([1, 2, 3], choose(False, above_one)))
    print(convert([1, 2], shout, ["none"]), convert([1, 2], None, ["none"]))
    print(mapped([1, 2], grow), maybe([1, 2], shout), maybe(["a"]))
    print(last_or([1, 2]), last_or(["a"], "b"), last_or(["a"], None))
    print(found([1, 2, 3], above_one), found(["a"], is_b))
    try:
        print(first([1, 2, 3], picky))
    except ValueError as error:
        print("caught", error)
    absent = first(["a"], is_b)
    if absent is None:
        print("absent")


main()
