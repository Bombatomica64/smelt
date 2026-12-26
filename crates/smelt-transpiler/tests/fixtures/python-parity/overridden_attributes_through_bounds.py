"""An attribute that a subclass gives as a property, read and written through a bound."""


class Shape:
    def __init__(self, area: float) -> None:
        self.area = area


class Plain(Shape):
    pass


class Square(Shape):
    def __init__(self, side: float) -> None:
        self.side = side

    @property
    def area(self) -> float:
        return self.side * self.side

    @area.setter
    def area(self, value: float) -> None:
        self.side = value / 2


def grow[S: Shape](s: S, by: float) -> S:
    s.area += by
    return s


def total[S: Shape](shapes: list[S]) -> float:
    return sum(s.area for s in shapes)


class Box[S: Shape]:
    def __init__(self, held: S) -> None:
        self.held = held

    def area(self) -> float:
        return self.held.area + 1


print(grow(Shape(1.0), 2.0).area, grow(Square(3.0), 1.0).side)
print(total([Square(2.0), Square(1.0)]), total([Shape(2.5), Plain(1.0)]))
print(Box(Square(2.0)).area(), Box(Shape(2.0)).area())
