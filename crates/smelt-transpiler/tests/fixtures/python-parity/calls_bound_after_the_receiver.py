from typing import Self


class K:
    def m(self, a: int = 1) -> str:
        return "m"

    def n(self) -> str:
        return "n"


def items(xs: list[int]) -> list[int]:
    print("items")
    return xs


def make() -> K:
    print("make")
    return K()


print(make().m(*items([])))
print(make().n(*items([])))


class C:
    def me(self) -> "C":
        return self

    def __call__(self) -> str:
        return "called"


class D(C):
    def tag(self) -> str:
        return "d"


def made() -> D:
    print("made")
    return D()


class S:
    def me(self) -> Self:
        return self


class T(S):
    def tag(self) -> str:
        return "t"


def mt() -> T:
    print("mt")
    return T()


made().me(*items([]))
print(made()(*items([])))
print(mt().me(*items([])).tag())
rows: list[list[int]] = [[], [1]]
for xs in rows:
    try:
        print(mt().me(*items(xs)).tag())
    except TypeError as e:
        print(e)


class P:
    @staticmethod
    def st() -> str:
        return "st"


def mp() -> P:
    print("mp")
    return P()


print(mp().st(*items([])))
