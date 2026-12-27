"""Instances of a class that inherits `<`, whose operand is declared as the
class above it."""

from typing import Any, Protocol


class Ordered(Protocol):
    def __lt__(self, other: Any, /) -> bool: ...


class Dog:
    def __init__(self, name: str, age: int) -> None:
        self.name = name
        self.age = age

    def __lt__(self, other: "Dog") -> bool:
        return self.age < other.age


class Hound(Dog):
    """Adds nothing."""


class Puppy(Dog):
    def __gt__(self, other: Dog) -> bool:
        print("  puppy gt", self.age, other.age)
        return self.age > other.age


class Runner(Dog):
    def __init__(self, name: str, age: int, speed: int) -> None:
        super().__init__(name, age)
        self.speed = speed

    def __lt__(self, other: Dog) -> bool:
        if isinstance(other, Runner):
            print("  than one at", other.speed)
        return self.age < other.age


class ByAge:
    age: int

    def __lt__(self, other: "ByAge") -> bool:
        return self.age < other.age


class Named:
    def __init__(self, name: str) -> None:
        self.name = name


class Cat(Named, ByAge):
    """Orders by its second base."""

    def __init__(self, name: str, age: int) -> None:
        super().__init__(name)
        self.age = age


class Paper:
    """No class below it adds or overrides anything."""

    def __init__(self, title: str, year: int) -> None:
        self.title = title
        self.year = year

    def __lt__(self, other: "Paper") -> bool:
        return self.year < other.year


class Draft(Paper):
    pass


class Ship:
    """Only its order sees what the class below it adds."""

    def __init__(self, name: str, length: int) -> None:
        self.name = name
        self.length = length

    def __lt__(self, other: "Ship") -> bool:
        if isinstance(other, Tanker):
            print("  carries", other.load)
        return self.length < other.length


class Tanker(Ship):
    def __init__(self, name: str, length: int, load: int) -> None:
        super().__init__(name, length)
        self.load = load


def first[T: Ordered](a: T, b: T) -> T:
    return a if a < b else b


def age_of_a_puppy(dog: Dog) -> int:
    return dog.age if isinstance(dog, Puppy) else -1


print(first(Hound("a", 5), Hound("b", 2)).name)
print(first(Runner("a", 5, 40), Runner("b", 2, 50)).speed)
print([runner.speed for runner in sorted([Runner("a", 5, 1), Runner("b", 2, 2)])])
print(min([Runner("a", 5, 1), Runner("b", 2, 2)]).name)
print(first(Cat("a", 5), Cat("b", 2)).name)
print(first(Draft("a", 5), Draft("b", 2)).title)
print(first(Tanker("a", 5, 40), Tanker("b", 2, 50)).load)
puppy: Dog = Puppy("p", 9)
print(first(Dog("o", 1), puppy).name)
print(age_of_a_puppy(puppy), age_of_a_puppy(Dog("o", 1)))
