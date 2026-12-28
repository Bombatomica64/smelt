from dataclasses import dataclass, field
from typing import Protocol


class Shape(Protocol):
    def area(self) -> int: ...


@dataclass
class Square:
    side: int

    def area(self) -> int:
        return self.side**2


class Circle:
    def __init__(self, radius: int) -> None:
        self.radius = radius

    def area(self) -> int:
        return 3 * self.radius**2

    def __str__(self) -> str:
        return f"circle of {self.radius}"

    def __repr__(self) -> str:
        return f"Circle({self.radius})"

    def __eq__(self, other: object) -> bool:
        return isinstance(other, Circle) and other.radius == self.radius

    def __hash__(self) -> int:
        return hash(self.radius)


@dataclass
class Drawing:
    shapes: list[Shape] = field(default_factory=list)
    main: Shape | None = None


square = Square(2)
circle = Circle(1)
drawing = Drawing([square, circle], circle)
print(drawing.shapes)
print(drawing)
print(drawing.main, repr(drawing.main), str(drawing.shapes[0]))
print(f"{drawing.shapes[0]!r} {drawing.shapes[1]}")
print(
    drawing.shapes[0] == Square(2),
    drawing.shapes[1] == Circle(1),
    drawing.shapes[0] == drawing.shapes[1],
)
print(
    drawing.shapes[0] is square,
    drawing.main is circle,
    drawing.shapes[0] is drawing.main,
    drawing.main is not None,
)
print(
    square in drawing.shapes, Circle(1) in drawing.shapes, Circle(2) in drawing.shapes
)
print(drawing.shapes.index(circle), drawing.shapes.count(Square(2)))
by_name: dict[str, Shape] = {"s": square, "c": circle}
print(by_name, by_name["s"] == square)
drawing.shapes.remove(Circle(1))
print(len(drawing.shapes), sum(shape.area() for shape in drawing.shapes))


def widest(first: Shape, second: Shape) -> Shape:
    return first if first.area() >= second.area() else second


best = widest(square, circle)
print(type(best).__name__, best == square, best is square, best.area())
if isinstance(best, Square):
    best.side = 5
print(square, square.area())
squares = {shape.side for shape in by_name.values() if isinstance(shape, Square)}
print(squares)
print([shape.radius if isinstance(shape, Circle) else 0 for shape in by_name.values()])
while isinstance(best, Square) and best.side > 3:
    best.side -= 1
print(best)
print([1, 2, 3].count(True), ["a"].index("a"))
print(Drawing([square]) == Drawing([Square(3)]), Drawing([square]) == Drawing([circle]))
