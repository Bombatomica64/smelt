from dataclasses import dataclass


class Shape:
    def __init__(self, name: str) -> None:
        self.name = name

    def __eq__(self, other: object) -> bool:
        print("shape eq")
        if not isinstance(other, Shape):
            return NotImplemented
        return self.name == other.name


class Square(Shape):
    def __init__(self, name: str, side: int) -> None:
        super().__init__(name)
        self.side = side

    def __eq__(self, other: object) -> bool:
        print("square eq")
        if not isinstance(other, Square):
            return NotImplemented
        return self.side == other.side


class Tiny(Square):
    pass


class Circle(Shape):
    pass


a = Shape("a")
b = Square("a", 1)
c: Shape = Square("b", 1)
d = Tiny("d", 1)
e = Circle("a")
print(a == b, b == a, b == c, c == b, b == d, d == b, a == e, e == b, b != a, a == Shape("b"))
shapes: list[Shape] = [a, b, d, e]
print(b in shapes, shapes.index(d), shapes.count(a))
print(shapes == [a, b, d, e], [b] == [Square("z", 1)], [c] == [a])


@dataclass
class Base:
    x: int


@dataclass
class Derived(Base):
    y: int


p: Base = Derived(1, 2)
q = Base(1)
print(p == q, q == p, p == Derived(1, 2), p == Derived(1, 3), q == Base(1))
