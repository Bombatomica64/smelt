# A base constructor and method that read what a subclass gives, live.
class Shape:
    side: int = 3
    unit = "m"

    def __init__(self, scale: int) -> None:
        self.area: int = self.side * self.side * scale
        self.note: str = self.unit

    def text(self) -> str:
        return f"{self.side}{self.unit} {self.area} {self.note}"


class Wide(Shape):
    side: int = 5


class Odd(Shape):
    unit = "ft"

    def __init__(self) -> None:
        super().__init__(2)
        self.side = self.side + 1


print(Shape(1).text(), Wide(1).text(), Odd().text())
Shape.side = 4
Wide.side = 6
Shape.unit = "cm"
print(Shape(1).text(), Wide(1).text(), Odd().text())


# Declared by the base, given a value below.
class Animal:
    legs: int

    def walk(self) -> str:
        return f"on {self.legs}"


class Dog(Animal):
    legs = 4


class Bird(Animal):
    legs: int = 2


for animal in [Dog(), Bird(), Animal()]:
    try:
        print(animal.walk())
    except AttributeError as error:
        print(error)
Dog.legs = 3
print(Dog().walk(), Bird().walk())


# Counting through the constructor's own store.
class Counter:
    count = 0

    def __init__(self) -> None:
        self.count = self.count + 1


one = Counter()
Counter.count = 10
two = Counter()
print(one.count, two.count, Counter.count)


# Several bases.
class Named:
    name = "named"


class Sized:
    size: int = 1


class Both(Named, Sized):
    pass


class Third(Named, Sized):
    name = "third"
    size = 9


both, third = Both(), Third()
Sized.size = 2
Named.name = "renamed"
print(both.name, both.size, third.name, third.size)
third.size = 11
Both.size = 5


def show(sized: Sized) -> int:
    return sized.size


print(show(both), show(third), show(Sized()), Third.size)
