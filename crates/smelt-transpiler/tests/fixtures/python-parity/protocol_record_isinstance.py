from dataclasses import dataclass
from typing import Protocol


class Walks(Protocol):
    def walk(self) -> str: ...


class Source[T](Protocol):
    def get(self) -> T: ...


class Named(Protocol):
    name: str

    def greet(self) -> str: ...


@dataclass
class Person:
    name: str

    def walk(self) -> str:
        return self.name + " walks"

    def greet(self) -> str:
        return self.name


class Student(Person):
    def greet(self) -> str:
        return "yo"


@dataclass(frozen=True)
class Point:
    x: int

    def walk(self) -> str:
        return "p"


@dataclass
class Box[T]:
    item: T

    def get(self) -> T:
        return self.item


@dataclass
class Fixed:
    size: int

    def get(self) -> int:
        return self.size


def f(who: Walks) -> str:
    return who.walk()


def g(source: Source[int]) -> int:
    return source.get()


def h(who: Named) -> str:
    return who.name + who.greet()


ws: list[Walks] = [Person("a"), Point(1), Student("s")]
ss: list[Source[int]] = [Box(1), Fixed(2)]
ns: list[Named] = [Person("a"), Student("s")]
for w in ws:
    print(f(w), type(w).__name__)
for s in ss:
    print(g(s))
for n in ns:
    print(h(n))
