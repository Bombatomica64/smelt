from dataclasses import dataclass
from typing import Any, Protocol


class Named(Protocol):
    name: str


class Walks(Protocol):
    def walk(self) -> str: ...


@dataclass
class Person:
    name: str

    def walk(self) -> str:
        return self.name + " walks"


def named(who: Named) -> str:
    return who.name


def walks(who: Walks) -> str:
    return who.walk()


def pick(value: Any) -> Any:
    return value


given = pick(Person("a"))
print(named(given), walks(given))

try:
    print(named(pick(3)))
except (TypeError, AttributeError):
    print("no name")
