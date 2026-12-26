"""An instance held as its base and found to be of the subclass has what it was
made with."""


class Dog:
    def __init__(self, name: str, age: int, weight: float) -> None:
        self.name = name
        self.age = age
        self.weight = weight
        self.tags = ["dog"]


class Puppy(Dog):
    def is_old(self) -> bool:
        return self.age > 1


def show(dog: Dog, other: Dog) -> None:
    if isinstance(dog, Puppy):
        print(dog.name, dog.age, dog.weight, dog.tags, dog.is_old(), dog.age > other.age)


show(Puppy("p", 9, 2.5), Dog("o", 1, 3.0))
