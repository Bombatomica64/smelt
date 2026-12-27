# Defaults of lambdas and nested functions run where the function is made.
from typing import Callable


def ev(n: str, v: int) -> int:
    print("ev", n)
    return v


class P:
    pass


g: Callable[[int], int] = lambda x, y=ev("lam", 5): x + y
print(g(1))
hs: list[Callable[[], int]] = [lambda i=i: i * 10 for i in range(3)]
print([h() for h in hs])


def mk(start: list[int] = [1]) -> int:
    start.append(1)
    return len(start)


print(mk(), mk(), mk([5]))


def dflt(f: Callable[[int], int] = lambda v: v + 1) -> int:
    return f(1)


print(dflt(), dflt(lambda v: v * 5))


def a() -> list[Callable[[], int]]:
    out: list[Callable[[], int]] = []
    for i in range(3):
        out.append(lambda i=i: i * 10)
    return out


print([h() for h in a()])


def b() -> list[Callable[[], int]]:
    out: list[Callable[[], int]] = []
    for i in range(3):
        k = i + 1

        def g(k: int = k, j: int = i * 2) -> int:
            return k + j

        out.append(g)
    return out


print([h() for h in b()])
hs: list[Callable[[], int]] = [lambda i=i + 1: i * 10 for i in range(3)]
print([h() for h in hs])
gs: list[Callable[[], int]] = [lambda: i * 10 for i in range(3)]
print([h() for h in gs])


def f() -> None:
    hs: list[Callable[[], int]] = [lambda i=i: i * 10 for i in range(3)]
    print([h() for h in hs])
    ks: list[Callable[[], int]] = []
    i = 0
    while i < 3:
        ks.append(lambda i=i: i * 10)
        i += 1
    print([h() for h in ks])


f()
