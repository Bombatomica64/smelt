"""Exceptions, and unions of exceptions and of functions, are equal when they are one object."""

from collections.abc import Callable


def a(x: int) -> int:
    return x


def b(x: str) -> int:
    return len(x)


class Bad(Exception):
    def __init__(self, n: int) -> None:
        super().__init__(n)
        self.n = n


def caught(n: int) -> Exception:
    try:
        raise Bad(n)
    except Exception as error:
        return error


def one_object() -> None:
    e, f = ValueError("x"), ValueError("x")
    s: list[ValueError | int] = [e, 1]
    t: list[ValueError | int] = [e, 1]
    u: list[ValueError | int] = [f, 1]
    print(s == t, s == u, s[0] == e, e in s, f in s)
    print(e == f, e == e, e is f, e != f, [e] == [f], [e] == [e])
    p: list[Callable[[int], int] | Callable[[str], int] | int] = [a, b, 3]
    q: list[Callable[[int], int] | Callable[[str], int] | int] = [a, b, 3]
    print(p == q, p[0] == q[1], p == [a, b, 4])
    g, h = caught(1), caught(1)
    print(g == h, g == g, g in [h], g in [g], h is h)
    k: list[Bad | ValueError] = [Bad(1), e]
    print(k == [Bad(1), e], k == [k[0], e], ValueError() == ValueError())


one_object()
