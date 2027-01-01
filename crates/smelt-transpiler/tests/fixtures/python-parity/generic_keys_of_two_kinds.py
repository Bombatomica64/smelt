"""One generic function that keys a dict by integers, texts, floats and instances."""

from collections.abc import Hashable
from typing import TypeVar

K = TypeVar("K", bound=Hashable)


def grouped(items: list[K]) -> dict[K, int]:
    found: dict[K, int] = {}
    for item in items:
        found[item] = found.get(item, 0) + 1
    return found


class Row:
    pass


row = Row()
numbers = grouped([1, 2, 1])
numbers[3] = 7
print(numbers, 2 in numbers)
print(grouped(["a", "b", "a"]), grouped([1.5, 1.5]), grouped([True, True]))
print(grouped([row, Row(), row])[row])
