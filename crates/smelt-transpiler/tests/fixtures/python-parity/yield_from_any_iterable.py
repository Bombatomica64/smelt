"""`yield from` over each kind of iterable."""

from collections.abc import Generator, Iterator
from typing import Any


class Bag:
    def __init__(self, items: list[int]) -> None:
        self.items = items

    def __iter__(self) -> Iterator[int]:
        return iter(self.items)


def flat(
    parts: tuple[int, ...], names: dict[str, int], seen: set[int], bag: Bag
) -> Iterator[int | str]:
    yield from parts
    yield from names
    yield from names.values()
    yield from seen
    yield from bag
    yield from range(2)
    yield from "xy"
    yield from (n * 2 for n in parts)
    yield from [1, 2]
    yield from [str(n) for n in parts]
    yield from enumerate_names(names)


def enumerate_names(names: dict[str, int]) -> Generator[str, None, int]:
    for name in names:
        yield name + "!"
    return len(names)


def pairs(names: dict[str, int]) -> Iterator[tuple[str, int]]:
    total = yield from names.items()
    print(total)
    count = yield from ((k, v + 1) for k, v in names.items())
    print(count)


def wide(names: dict[str, int]) -> Generator[int | str, None, int]:
    count = yield from enumerate_names(names)
    return count + 1


def anything(value: Any) -> Iterator[Any]:
    yield from value


def main() -> None:
    names = {"a": 1, "b": 2}
    print(list(flat((1, 2), names, {7}, Bag([8, 9]))))
    print(list(pairs(names)))
    running = wide(names)
    print(next(running), next(running))
    try:
        next(running)
    except StopIteration as stop:
        print(stop.value)
    print(list(anything((1, "a"))), list(anything("ab")), list(anything(Bag([3]))))


main()
