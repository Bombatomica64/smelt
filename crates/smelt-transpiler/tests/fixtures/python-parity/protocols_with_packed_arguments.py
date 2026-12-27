"""Protocols with `*args` or `**kwargs`, given functions that have them too."""

from collections.abc import Callable
from typing import Protocol


class Log(Protocol):
    def __call__(self, text: str, *rest: int) -> None: ...


class Tags(Protocol):
    def __call__(self, text: str, **tags: int) -> None: ...


def log(text: str, *rest: int) -> None:
    print(text, len(rest))


def tagged(text: str, **tags: int) -> None:
    print(text, sorted(tags.items()))


def lists(*rows: list[int]) -> None:
    print(len(rows), [sum(row) for row in rows])


def one(*rest: int) -> int:
    return len(rest)


def run(call: Log) -> None:
    call("a", 1, 2)
    call("b")


def run_named(*, call: Log) -> None:
    call("n", 1, 2)


def run_tags(call: Tags) -> None:
    call("t", b=2, a=1)


def give(call: Callable[[list[int]], None]) -> None:
    call([1, 2, 3])


def number(call: Callable[[int], int]) -> int:
    return call(7)


run(log)
run_named(call=log)
run_tags(tagged)
give(lists)
print(number(one))


class Gather[T](Protocol):
    def __call__(self, first: T, *rest: T) -> int: ...


def count(first: int, *rest: int) -> int:
    return first + len(rest)


def words(first: str, *rest: str) -> int:
    return len(first) + len(rest)


def gathered(call: Gather[int]) -> int:
    return call(10, 1, 2)


def spoken(call: Gather[str]) -> int:
    return call("ab", "c")


print(gathered(count), spoken(words))
