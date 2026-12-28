from collections.abc import Iterator
from typing import Any


class Bag:
    def __init__(self, items: list[int]) -> None:
        self.items = items

    def __iter__(self) -> Iterator[int]:
        return iter(self.items)


def main(a: Any) -> None:
    print(1 in a, 5 in a, list(a), sum(a), max(a), sorted(a))
    b, c = a
    print(b, c)


main(Bag([1, 2]))
main([1, 2])
