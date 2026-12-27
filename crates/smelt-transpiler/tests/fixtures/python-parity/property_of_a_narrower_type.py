from dataclasses import dataclass


class Animal:
    pass


class Dog(Animal):
    def bark(self) -> str:
        return "wuf"


class Home:
    pet: Animal
    size: float = 1.5
    count: int

    def pets(self) -> bool:
        return isinstance(self.pet, Dog)


class Kennel(Home):
    @property
    def pet(self) -> Dog:
        return Dog()

    @pet.setter
    def pet(self, value: Animal) -> None:
        print("moved in")

    @property
    def size(self) -> float:
        return 2.5

    @size.setter
    def size(self, value: float) -> None:
        print("size", value)

    @property
    def count(self) -> bool:
        return True

    @count.setter
    def count(self, value: int) -> None:
        print("count", value)


def look(home: Home) -> None:
    try:
        print(home.pets(), home.size, home.count)
    except AttributeError as error:
        print(error)


look(Home())
home = Home()
home.pet = Animal()
home.count = 3
look(home)
kennel = Kennel()
look(kennel)
as_home: Home = kennel
as_home.pet = Dog()
as_home.size = 4.0
as_home.count = 5
print(kennel.pet.bark(), kennel.size, kennel.count)
