# Methods with *args and **kwargs, and keywords through a protocol.
from typing import Protocol


class P(Protocol):
    def __call__(self, a: int, b: int = 5, *, c: str = "p") -> str: ...


def reached(a: int, b: int = 7, *, c: str = "f") -> str:
    return f"{a} {b} {c}"


def call(fn: P) -> str:
    return fn(1) + "/" + fn(1, c="q")


print(call(reached))
p: P = reached
print(p(1, c="z"), p(a=3, b=4))
xs: list[P] = [reached]
print(xs[0](2), xs[0](2, b=1))


class K:
    def m(self, a: int, b: int = 3, *r: int, **k: int) -> str:
        return f"{a} {b} {r} {k}"

    @staticmethod
    def s(a: int = 1) -> int:
        return a

    @classmethod
    def n(cls, a: int = 2) -> int:
        return a


b = K().m
print(K().m(1), K().m(1, 2, 3, z=4), K.s(), K.n(), K.n(5), K.s(a=3))
print(b(1), b(1, 2, 3))
