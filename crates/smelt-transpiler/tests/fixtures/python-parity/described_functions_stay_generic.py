from collections.abc import Callable
from typing import Any


class Held[T]:
    def __init__(self, v: T) -> None:
        self.v = v


def lifted[T, U](f: Callable[[T], U]) -> Callable[[Held[T]], Held[U]]:
    return lambda h: Held(f(h.v))


def loud[**P, R](f: Callable[P, R]) -> Callable[P, R]:
    def inner(*args: P.args, **kwargs: P.kwargs) -> R:
        print("call")
        return f(*args, **kwargs)

    return inner


@loud
def plus(a: int, b: int = 2) -> int:
    return a + b


def boxed[T](x: T) -> Any:
    return x


# A lambda and a decorator of a generic function.
print(lifted(lambda n: n + 1)(Held(2)).v, lifted(lambda s: len(s))(Held("abc")).v)
print(plus(1), plus(1, 5))


# A program that describes its functions: this call needs it.
def repeated[T](x: T, times: int = 2) -> list[T]:
    return [x] * times


loose: Any = repeated
print(loose(3), loose("a", times=3))
kept = boxed([1])
kept.append(2)
print(kept, boxed(None), boxed("a"))
