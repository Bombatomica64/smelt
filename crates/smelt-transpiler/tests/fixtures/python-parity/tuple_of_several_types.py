"""A loop over a tuple whose items are of several types: the loop variable is
each item as it is, not a copy of it in the first one's type."""


class Square:
    def __init__(self, side: float) -> None:
        self.side = side

    def area(self) -> float:
        return self.side * self.side


class Circle:
    def __init__(self, radius: float) -> None:
        self.radius = radius

    def area(self) -> float:
        return 3.5 * self.radius


for shape in (Square(2.0), Circle(1.0)):
    print(shape.area())
print([shape.area() for shape in (Circle(1.0), Square(2.0))])
print(max(shape.area() for shape in (Circle(1.0), Square(2.0))))


# With a class both extend.
class Animal:
    def noise(self) -> str:
        return "..."


class Dog(Animal):
    def __init__(self, name: str) -> None:
        self.name = name

    def noise(self) -> str:
        return f"{self.name} barks"


class Cat(Animal):
    def noise(self) -> str:
        return "miaow"


for animal in (Dog("Rex"), Cat(), Animal()):
    print(animal.noise())


# The item is the object in the tuple.
def grow(shapes: tuple[Square, Circle]) -> None:
    for shape in shapes:
        if isinstance(shape, Circle):
            shape.radius = 10.0
        else:
            shape.side += 1.0


square, circle = Square(1.0), Circle(1.0)
grow((square, circle))
print(square.area(), circle.area())


# Builtin values, None among them.
for value in (1, "a", None, 2.5, True):
    print(value, str(value), f"{value}")
for number in (1, 2.5):
    print(number)
for maybe in (1, None):
    print(maybe)
print([str(item) for item in (1, "a")], any(item == 2.5 for item in (1, 2.5)))


def shout(pair: tuple[int, str]) -> None:
    for part in pair:
        if isinstance(part, int):
            print(part + 1)
        else:
            print(part.upper())


shout((1, "b"))
