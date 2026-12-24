"""A default runs once, when the program reaches the definition it belongs to."""

from dataclasses import dataclass

n = 1


def made(name: str) -> list[int]:
    print("made", name, n)
    return [n]


class Config:
    def __init__(self) -> None:
        print("config")
        self.k = 3


print("a")


def f(xs: list[int] = made("f"), c: Config = Config()) -> int:
    return len(xs) + c.k


print("b")
n = 2


class P:
    k: int = 1

    def m(self, xs: list[int] = made("P.m")) -> int:
        xs.append(1)
        return len(xs)

    def o(self, ys: list[int] = made("P.o")) -> int:
        return ys[0]


@dataclass
class D:
    v: int = len(made("D"))


n = 3
print(f(), P().m(), P().m(), P().o(), D().v)


def g(xs: list[int] = made("g")) -> None:
    pass
