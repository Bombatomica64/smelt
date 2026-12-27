from dataclasses import dataclass
from typing import Protocol, runtime_checkable


@runtime_checkable
class Named(Protocol):
    name: str


@runtime_checkable
class Walks(Protocol):
    def walk(self) -> str: ...


@runtime_checkable
class Runs(Walks, Protocol):
    def run(self) -> str: ...


@dataclass
class Person:
    name: str

    def walk(self) -> str:
        return self.name + " walks"


@dataclass
class Runner(Person):
    def run(self) -> str:
        return self.name + " runs"


@dataclass
class Rock:
    weight: int


def ask(what: Person | Rock) -> str:
    if isinstance(what, Walks):
        return what.walk()
    return "still"


def base(who: Person) -> str:
    if isinstance(who, Runs):
        return who.run()
    return "slow"


def other(who: Named) -> str:
    if isinstance(who, Walks):
        return who.walk()
    return "no legs"


def anything(value: object) -> tuple[bool, bool, bool]:
    return isinstance(value, Named), isinstance(value, Walks), isinstance(value, Runs)


@dataclass
class Tag:
    name: str


print(ask(Person("a")), ask(Rock(1)))
print(base(Person("a")), base(Runner("b")))
print(other(Person("a")), other(Tag("t")), other(Runner("c")))
print(
    anything(Person("a")),
    anything(Rock(1)),
    anything(Runner("r")),
    anything(3),
    anything("s"),
)
print(isinstance(Rock(1), Named), isinstance(Person("p"), (Rock, Named)))
