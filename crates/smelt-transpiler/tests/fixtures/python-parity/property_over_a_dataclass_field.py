from dataclasses import dataclass


@dataclass
class Point:
    x: int
    y: int

    def total(self) -> int:
        return self.x + self.y


class Fixed(Point):
    def __init__(self) -> None:
        self.y = 7

    @property
    def x(self) -> int:
        return 40

    @x.setter
    def x(self, value: int) -> None:
        print("x", value)


def total(point: Point) -> int:
    point.x = 1
    return point.total()


print(total(Point(5, 6)), total(Fixed()))
print(Point(1, 2) == Point(1, 2), repr(Point(1, 2)), Fixed())
