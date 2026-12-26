from collections.abc import Iterable, Sequence


def used(xs: Iterable[int]) -> int:
    return sum(xs)


def fine(xs: Sequence[int]) -> int:
    return len(xs)
