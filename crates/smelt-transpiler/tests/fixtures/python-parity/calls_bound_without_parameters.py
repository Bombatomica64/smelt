from typing import Callable


def z() -> int:
    print("called")
    return 7


class K:
    def m(self) -> str:
        return "m"

    @staticmethod
    def s() -> str:
        return "s"

    @classmethod
    def c(cls) -> str:
        return "c"


class N:
    def __init__(self) -> None:
        self.t = "n"


class Bare:
    t = "bare"


def items(xs: list[int]) -> list[int]:
    print("items")
    return xs


def make() -> K:
    print("make")
    return K()


def show(run: Callable[[], str]) -> None:
    try:
        print(run())
    except TypeError as e:
        print("TypeError:", e)


rows: list[list[int]] = [[], [1], [1, 2]]
for xs in rows:
    show(lambda: str(z(*xs)))
    show(lambda: str(z(*items(xs), *xs)))
    show(lambda: K().m(*xs))
    show(lambda: make().m(*items(xs)))
    show(lambda: K.s(*xs))
    show(lambda: K.c(*xs))
    show(lambda: N(*xs).t)
    show(lambda: str(z(*xs)) + str(z(*[])))
ds: list[dict[str, int]] = [{}, {"a": 1}]
for d in ds:
    show(lambda: str(z(**d)))
    show(lambda: make().m(**d))
    show(lambda: N(**d).t)


def outer(xs: list[int]) -> str:
    def inner() -> str:
        return "inner"

    f = inner
    return inner(*xs) + f()


for xs in rows:
    show(lambda: outer(xs))
    try:
        z(*xs)
    except TypeError as e:
        print("statement", e)


class Empty:
    x = 3

class Sub(Empty):
    pass

def bare(xs: list[int], kw: dict[str, int]) -> str:
    out = ""
    try:
        out += str(Empty(*xs).x)
    except TypeError as e:
        out += str(e)
    try:
        out += " " + str(Sub(**kw).x)
    except TypeError as e:
        out += " " + str(e)
    try:
        out += " " + str(Empty(*xs, **kw).x)
    except TypeError as e:
        out += " " + str(e)
    return out

print(bare([], {}))
print(bare([1], {}))
print(bare([], {"a": 1}))
