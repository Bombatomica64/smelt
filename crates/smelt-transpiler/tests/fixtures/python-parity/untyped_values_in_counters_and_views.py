from collections import Counter, deque
from typing import Any


class Money:
    def __init__(self, n: int) -> None:
        self.n = n

    def __add__(self, other: object) -> "Money":
        return Money(self.n + (other.n if isinstance(other, Money) else 1))

    def __radd__(self, other: int) -> "Money":
        return Money(self.n + other)

    def __repr__(self) -> str:
        return f"Money({self.n})"


def main(a: Any, d: Any, m: Any) -> None:
    print(deque(a), Counter(a), sorted(Counter(d)))
    print(dict(d.items()), list(d.keys()))
    print(
        sorted(d.keys() & {"k", "z"}),
        sorted(d.keys() | {"z"}),
        sorted(d.keys() ^ {"k"}),
        sorted(d.keys() - {"k"}),
    )
    print(1 + m, m + 2, sum([m]), sum([m, m]))


main((1, 2, 1), {"k": 1, "j": 2}, Money(3))
main("abca", {"k": 1}, Money(4))
