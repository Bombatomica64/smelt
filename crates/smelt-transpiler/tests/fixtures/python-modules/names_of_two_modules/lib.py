from collections.abc import Iterable, Sequence

LIMIT = 3


class Box[T]:
    def __init__(self, v: T) -> None:
        self.v = v


def label(n: int) -> str:
    return f"lib{n}"


def total(xs: Iterable[int], scale: int = LIMIT) -> str:
    seen = Box(0)
    for x in xs:
        seen.v += x * scale
    return label(seen.v)


def grow[T](xs: Sequence[T]) -> list[T]:
    def again(more: Sequence[T]) -> list[T]:
        return [m for m in more]

    return again(xs) + list(xs)
