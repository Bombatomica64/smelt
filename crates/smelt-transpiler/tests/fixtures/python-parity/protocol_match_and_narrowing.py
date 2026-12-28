from dataclasses import dataclass
from enum import Enum
from typing import Any, NamedTuple, Protocol, runtime_checkable


@runtime_checkable
class Named(Protocol):
    name: str


@runtime_checkable
class Sized2(Protocol):
    def __len__(self) -> int: ...


@runtime_checkable
class Walks(Protocol):
    def walk(self) -> str: ...


class Animal:
    def __init__(self, kind: str) -> None:
        self.kind = kind


class Dog(Animal):
    def walk(self) -> str:
        return "dog walks"


class Cat(Animal):
    name: str

    def walk(self) -> str:
        return "cat walks"


class Fish(Animal):
    name: str = "fish"


class Color(Enum):
    RED = 1


class Point(NamedTuple):
    name: str
    x: int


@dataclass
class Tag:
    name: str

    def __len__(self) -> int:
        return len(self.name)


def takes_walks(who: Walks) -> str:
    return who.walk()


def takes_animal(who: Animal) -> str:
    return who.kind


def ask(who: Animal) -> str:
    if isinstance(who, Walks):
        return f"{who.kind} {who.walk()} {takes_walks(who)} {takes_animal(who)}"
    return who.kind


print(ask(Dog("d")), "|", ask(Cat("c")), "|", ask(Fish("f")))


def loose(value: Any) -> str:
    if isinstance(value, Walks):
        return takes_walks(value)
    if isinstance(value, Named):
        return "named " + value.name
    if isinstance(value, Sized2):
        return f"sized {len(value)}"
    return "none"


for item in [
    Dog("d"),
    Fish("f"),
    Color.RED,
    Point("p", 1),
    Tag("tag"),
    "text",
    [1, 2],
    {"a": 1},
    3,
    None,
    (1, 2, 3),
]:
    print(loose(item))


def held(value: Named) -> str:
    match value:
        case Walks():
            return "walks"
        case Sized2() as sized:
            return f"sized {len(sized)}"
        case Named(name=name):
            return name


print(held(Fish("f")), held(Tag("abc")))


def generic[T](value: T) -> bool:
    return isinstance(value, Named)


print(generic(Tag("x")), generic(1), generic(Dog("d")))


def not_named(value: Named | int) -> str:
    if isinstance(value, int):
        return "int"
    return value.name


print(not_named(3), not_named(Tag("x")))


def early(value: Animal) -> str:
    if not isinstance(value, Walks):
        return "no"
    return value.walk() + value.kind


print(early(Dog("d")), early(Fish("f")))
print({type(each).__name__ for each in [Tag("q")]})
