"""A container inside another, in a field and in a module variable."""

from collections.abc import Callable
from typing import Any

SHARED = [1, 2]
TABLE: dict[str, list[int]] = {"a": [1]}


class Box:
    def __init__(self, items: list[int]) -> None:
        self.items = items
        self.names: dict[str, int] = {}

    def add(self, item: Any) -> None:
        held: Any = self.items
        held.append(item)

    def name(self, key: str, value: Any) -> None:
        held: Any = self.names
        held[key] = value


def push(target: Any, value: Any) -> None:
    target.append(value)


def same(xs: list[Any], value: str) -> None:
    xs.append(value)


def read(xs: list[int], at: int) -> int:
    return xs[at]


def attempt(run: Callable[[], int]) -> str:
    try:
        return str(run())
    except TypeError:
        return "refused"


def main() -> None:
    push(SHARED, "s")
    print(SHARED, len(SHARED))
    push(TABLE["a"], None)
    print(TABLE, TABLE["a"] == [1])
    box = Box([5])
    box.add("text")
    box.name("k", "v")
    print(box.items, box.names, len(box.items), len(box.names))
    print(
        attempt(lambda: read(box.items, 0) + 0), attempt(lambda: read(box.items, 1) + 0)
    )
    print(attempt(lambda: box.names["k"] + 0))
    rows = [[1], [2]]
    push(rows, 3)
    push(rows[0], "in")
    print(rows, len(rows), rows[0])
    dynamic: Any = [1, 2]
    numbers: list[int] = dynamic
    dynamic.append(3)
    numbers.append(4)
    print(dynamic, numbers, dynamic is numbers)
    dynamic.append("five")
    print(dynamic, numbers)
    mixed: list[Any] = [1]
    slot: Any = mixed
    typed: list[int] = slot
    same(mixed, "x")
    print(typed, mixed, slot)
    typed.append(2)
    print(typed, mixed, slot)
    pair = ([1], {"k": 2})
    held: Any = pair
    held[0].append("p")
    held[1]["z"] = [0]
    print(pair, held == pair)
    both = [1]
    one: Any = both
    two: Any = both
    one.append("1")
    two.append(2)
    print(both, one, two, one is two)
    print(f"{both} {both!r}", str(both))
    copy: Any = both
    copy.clear()
    both.append(7)
    print(both, both[0] + 1)


main()
