from dataclasses import dataclass
from typing import Protocol


class Walks(Protocol):
    def walk(self) -> str: ...


class Named(Protocol):
    name: str


@dataclass
class Person:
    name: str

    def walk(self) -> str:
        return self.name + " walks"


class Student(Person):
    pass


def named(who: Named) -> object:
    return who


def walks(who: Walks) -> object:
    return who


p = Person("a")
s = Student("b")
print(named(p), named(s))
print(
    isinstance(named(p), Person), isinstance(named(s), Student), type(named(s)).__name__
)
print(walks(p), isinstance(walks(p), Person), type(walks(s)).__name__)
print(named(p) is p, walks(p) is p, named(p) == p)
