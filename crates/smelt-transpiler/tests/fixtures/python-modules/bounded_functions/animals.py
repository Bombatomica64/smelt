from typing import Protocol


class Named(Protocol):
    @property
    def name(self) -> str: ...

    def rename(self, to: str) -> str: ...


class Dog:
    def __init__(self, name: str) -> None:
        self._name = name

    @property
    def name(self) -> str:
        return "dog " + self._name

    def rename(self, to: str) -> str:
        old = self._name
        self._name = to
        return old


def label[A: Named](a: A) -> A:
    print("label", a.name)
    return a


def rename_twice[A: Named](a: A) -> str:
    return a.rename("x") + a.rename("y")


def smallest[N: int](a: N, b: N) -> N:
    return a if a < b else b
