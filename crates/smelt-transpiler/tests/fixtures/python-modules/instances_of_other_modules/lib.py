from typing import Callable


class Plain:
    def __init__(self, k: int) -> None:
        self.k = k

    def __call__(self, n: int) -> int:
        return n * self.k


class Of[**P, R]:
    def __init__(self, f: Callable[P, R]) -> None:
        self.f = f

    def __call__(self, *args: P.args, **kwargs: P.kwargs) -> R:
        return self.f(*args, **kwargs)


def neg(n: int) -> int:
    return -n


def joined(a: str, b: str = "-") -> str:
    return a + b


def mk[**P, R](f: Callable[P, R]) -> Of[P, R]:
    return Of(f)


def use() -> str:
    return e("in") + str(d(5))


a = Plain(2)
b: Plain = Plain(3)
c = Of(neg)
d = mk(neg)
e = mk(joined)
