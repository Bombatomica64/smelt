import functools
from collections.abc import Callable
from typing import ParamSpec, TypeVar

P = ParamSpec("P")
R = TypeVar("R")
log: list[str] = []


def logged(f: Callable[P, R]) -> Callable[P, R]:
    @functools.wraps(f)
    def inner(*args: P.args, **kwargs: P.kwargs) -> R:
        log.append("call")
        return f(*args, **kwargs)

    return inner


def retry[**Q, S](times: int) -> Callable[[Callable[Q, S]], Callable[Q, S]]:
    def deco(f: Callable[Q, S]) -> Callable[Q, S]:
        def inner(*args: Q.args, **kwargs: Q.kwargs) -> S:
            for i in range(times - 1):
                print("try", i)
            return f(*args, **kwargs)

        return inner

    return deco


def call(f: Callable[P, R], *args: P.args, **kwargs: P.kwargs) -> R:
    return f(*args, **kwargs)


def twice(f: Callable[[int], int]) -> Callable[[int], int]:
    print("twice made")

    def inner(n: int) -> int:
        return f(f(n))

    return inner
