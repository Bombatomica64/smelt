"""Generic functions that also append to a list argument, one of each language."""

from collections.abc import Callable
from typing import TypeVar

from keeping import Shelf, keepLater, keepPair

T = TypeVar("T")


class Shape:
    def __init__(self, sides: int) -> None:
        self.sides = sides

    def __add__(self, other: object) -> "Shape":
        if not isinstance(other, Shape):
            return NotImplemented
        return Shape(self.sides + other.sides)

    def merge(self, other: object) -> "Shape":
        if not isinstance(other, Shape):
            return NotImplemented
        return self + other


def asked(answer: Callable[[str], str | None], name: str) -> bool:
    return answer(name) is None


def keep_some(value: T, seen: list[T]) -> T | None:
    seen.append(value)
    return value if len(seen) > 1 else None


def keep_named(value: T, seen: list[T]) -> dict[str, T]:
    seen.append(value)
    picked = value if len(seen) > 1 else None
    return {"first" if picked is None else "later": value}


def main() -> None:
    seen: list[Shape] = []
    square = Shape(4)
    print(keep_some(square, seen) is None)
    some = keep_some(square, seen)
    if some is not None:
        some.sides = 5
    print(square.sides, some is square)
    keep_named(square, seen)["later"].sides = 6
    print(square.sides, len(seen))

    names: list[str] = []
    print(
        keep_some("a", names) is None,
        keep_some("b", names),
        keep_named("c", names),
        names,
    )

    texts: list[str] = []
    print(keepLater("a", texts) is None)
    later = keepLater("b", texts)
    if later is not None:
        print(later.upper())
    print(keepPair("c", texts), texts)

    # `null` of TypeScript beside a method that answers `NotImplemented`.
    print((square + Shape(2)).sides, square.__add__(square).sides)
    shelf = Shelf()
    print(shelf.first is None, shelf.keep("a"), shelf.keep("b"))
    before = shelf.keep("c")
    if before is not None and shelf.first is not None:
        print(before.upper(), shelf.first.upper())
    empty = Shelf()
    print(empty.merge("x"), shelf.merge("x"), square.merge(square).sides)
    keep = empty.keep
    print(keep("d"), keep("e"), asked(Shelf().keep, "f"), asked(empty.keep, "g"))


main()
