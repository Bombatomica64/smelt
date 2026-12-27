from dataclasses import dataclass


@dataclass
class Shape:
    name: str


@dataclass
class Square(Shape):
    side: int


@dataclass
class Tile(Square):
    color: str


class Refused(ValueError):
    def __init__(self, code: int) -> None:
        super().__init__(code)
        self.code = code


def area(shape: Shape | None) -> int:
    if isinstance(shape, Square):
        return shape.side * shape.side
    return -1 if shape is None else 0


def kind(shape: Shape | None) -> str:
    if isinstance(shape, Tile):
        return shape.color
    elif isinstance(shape, Square):
        return f"square {shape.side}"
    elif isinstance(shape, Shape):
        return shape.name
    return "none"


def code(error: BaseException | None) -> int:
    if isinstance(error, Refused):
        return error.code
    if isinstance(error, ValueError):
        return len(str(error))
    return -1 if error is None else 0


for shape in [Square("s", 3), Tile("t", 2, "red"), Shape("dot"), None]:
    print(area(shape), kind(shape))
for error in [Refused(4), ValueError(1, 2), KeyError("k"), None]:
    print(code(error))
