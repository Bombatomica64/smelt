"""Generic functions that also append to a list argument, one of each language."""

from typing import TypeVar

from keeping import keepLater, keepPair

T = TypeVar("T")


class Shape:
    def __init__(self, sides: int) -> None:
        self.sides = sides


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
    print(keep_some("a", names) is None, keep_some("b", names), keep_named("c", names), names)

    texts: list[str] = []
    print(keepLater("a", texts) is None)
    later = keepLater("b", texts)
    if later is not None:
        print(later.upper())
    print(keepPair("c", texts), texts)


main()
