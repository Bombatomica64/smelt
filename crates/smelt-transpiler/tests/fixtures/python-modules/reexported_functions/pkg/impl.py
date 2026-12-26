from collections.abc import Callable, Iterable

from .base import Seqs, total


type Pair[T] = tuple[T, T]


def first(xs: Seqs[int], more: Iterable[int]) -> int:
    return total(more) + len(xs)


def logged[**P, R](f: Callable[P, R]) -> Callable[P, R]:
    def inner(*args: P.args, **kwargs: P.kwargs) -> R:
        print("call")
        return f(*args, **kwargs)

    return inner
