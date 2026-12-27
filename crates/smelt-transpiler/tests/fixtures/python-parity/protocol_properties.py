from abc import abstractmethod
from typing import Protocol


class Animal:
    def noise(self) -> str:
        return "..."


class Dog(Animal):
    def noise(self) -> str:
        return "wuf"


class HasArea(Protocol):
    @property
    def area(self) -> float: ...

    @abstractmethod
    def name(self) -> str: ...


class Owner(Protocol):
    @property
    @abstractmethod
    def pet(self) -> Animal: ...

    @property
    def age(self) -> int: ...

    @age.setter
    def age(self, value: int) -> None: ...


class Square:
    def __init__(self, side: float) -> None:
        self.side = side

    @property
    def area(self) -> float:
        return self.side * self.side

    def name(self) -> str:
        return "square"


class Flat:
    area: float = 2.5

    def name(self) -> str:
        return "flat"


class Late:
    area: float

    def name(self) -> str:
        return "late"


class Walker:
    def __init__(self) -> None:
        self.pet: Animal = Dog()
        self.age: int = 3


class Kennel:
    @property
    def pet(self) -> Dog:
        return Dog()

    @property
    def age(self) -> int:
        return 40

    @age.setter
    def age(self, value: int) -> None:
        print("age", value)


def describe(shape: HasArea) -> str:
    return f"{shape.name()} {shape.area:.2f}"


def total(shapes: list[HasArea]) -> float:
    return sum(shape.area for shape in shapes)


def birthday(owner: Owner) -> str:
    owner.age += 1
    return f"{owner.pet.noise()} {owner.age}"


print(describe(Square(3.0)), describe(Flat()))
print(total([Square(2.0), Flat()]))
try:
    print(describe(Late()))
except AttributeError as error:
    print(error)
print(birthday(Walker()), birthday(Kennel()))
