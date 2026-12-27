from collections.abc import Iterable

type Seqs[T] = list[T]


def total(xs: Iterable[int]) -> int:
    return sum(xs)
