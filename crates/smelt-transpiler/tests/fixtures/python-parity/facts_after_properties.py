"""A test of an attribute no longer holds after a property, an operator or a callback."""

from collections.abc import Callable


class Holder:
    def __init__(self) -> None:
        self.word: str | None = "abc"
        self.limit = 0

    @property
    def size(self) -> int:
        self.word = None
        return 1

    @property
    def level(self) -> int:
        return self.limit

    @level.setter
    def level(self, value: int) -> None:
        self.limit = value
        self.word = None

    def __add__(self, other: int) -> int:
        self.word = None
        return other

    def rank(self, number: int) -> int:
        self.word = None
        return -number


def by_property(holder: Holder) -> None:
    if holder.word is not None:
        print(holder.size)
        print(holder.word.upper())


def by_setter(holder: Holder) -> None:
    if holder.word is not None:
        holder.level = 4
        print(holder.limit)
        print(holder.word.upper())


def by_operator(holder: Holder) -> None:
    if holder.word is not None:
        print(holder + 2)
        print(holder.word.upper())


def by_key(holder: Holder) -> None:
    if holder.word is not None:
        print(sorted([1, 2], key=holder.rank))
        print(holder.word.upper())


def by_key_in_place(holder: Holder) -> None:
    numbers = [1, 2]
    if holder.word is not None:
        numbers.sort(key=holder.rank)
        print(numbers, holder.word.upper())


def by_map(holder: Holder) -> None:
    if holder.word is not None:
        print(list(map(holder.rank, [1])))
        print(holder.word.upper())


def in_a_loop(holder: Holder) -> None:
    if holder.word is not None:
        for _ in range(2):
            print(holder.word.upper())
            print(holder.size)


def untouched(holder: Holder) -> None:
    if holder.word is not None:
        print(holder.limit, sorted([2, 1]), holder.word.upper())


CHECKS: list[tuple[str, Callable[[Holder], None]]] = [
    ("property", by_property),
    ("setter", by_setter),
    ("operator", by_operator),
    ("key", by_key),
    ("key in place", by_key_in_place),
    ("map", by_map),
    ("loop", in_a_loop),
    ("untouched", untouched),
]

for name, check in CHECKS:
    try:
        check(Holder())
    except AttributeError as error:
        print(name, error)
