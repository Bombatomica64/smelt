from typing import Protocol


class Named(Protocol):
    name: str


class A:
    name: str


def show(n: Named) -> str:
    return n.name


a = A()
try:
    print(show(a))
except AttributeError as error:
    print(error)
a.name = "a"
print(show(a))
