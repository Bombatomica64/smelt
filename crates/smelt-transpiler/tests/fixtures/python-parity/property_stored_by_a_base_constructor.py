class Shape:
    def __init__(self, side: int) -> None:
        print("init", side)
        self.side = side
        self.label: str = f"s{self.side}"

    def grow(self) -> None:
        self.side += 1


class Square(Shape):
    def __init__(self, side: int) -> None:
        self.log: list[int] = []
        super().__init__(side)
        self.extra = 1

    @property
    def side(self) -> int:
        return self.log[-1] * 10

    @side.setter
    def side(self, value: int) -> None:
        self.log.append(value)


class Cube(Square):
    pass


class Plain(Shape):
    pass


def use(shape: Shape) -> str:
    shape.grow()
    shape.side = shape.side + 2
    return f"{shape.side} {shape.label}"


for shape in [Shape(1), Square(2), Cube(3), Plain(4)]:
    print(use(shape))
square = Square(5)
use(square)
print(square.log)
