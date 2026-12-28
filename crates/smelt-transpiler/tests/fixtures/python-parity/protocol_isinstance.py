from dataclasses import dataclass
from typing import Protocol


class Named(Protocol):
    name: str

    def greet(self) -> str: ...


@dataclass
class Person:
    name: str

    def greet(self) -> str:
        return "hi " + self.name


class Student(Person):
    def greet(self) -> str:
        return "yo " + self.name


class Robot:
    def __init__(self, name: str) -> None:
        self.name = name
        self.battery = 3

    def greet(self) -> str:
        return "beep"


@dataclass
class Badge:
    owner: Named


def shown(who: Named) -> str:
    return f"{who.name} {isinstance(who, Robot)} {isinstance(who, Person)} {isinstance(who, Student)}"


def either(who: Named) -> bool:
    return isinstance(who, (Robot, Student))


def battery(who: Named) -> int:
    if isinstance(who, Robot):
        who.battery -= 1
        return who.battery
    return -1


def matched(who: Named) -> str:
    match who:
        case Robot(battery=level):
            return f"robot {level}"
        case Student():
            return "student"
        case Person(name=name):
            return f"person {name}"
        case _:
            return "other"


people: list[Named] = [Person("a"), Student("b"), Robot("c")]
for each in people:
    print(shown(each), either(each), battery(each), matched(each), type(each).__name__)
print([isinstance(each, Robot) for each in people])
print(
    isinstance(Badge(Robot("d")).owner, Robot),
    isinstance(Badge(Person("e")).owner, Robot),
)


def maybe(who: Named | None) -> bool:
    return isinstance(who, Robot)


print(maybe(None), maybe(Robot("f")), maybe(Person("g")))
robots = [each for each in people if isinstance(each, Robot)]
print(len(robots), robots[0].battery)
kept = robots[0]
kept.battery = 9
print(battery(people[2]))
