"""`isinstance` of a class below the static type, in an optional and a union too."""


class Shape:
    def __init__(self, name: str) -> None:
        self.name = name


class Square(Shape):
    def __init__(self, side: int) -> None:
        super().__init__("square")
        self.side = side


class Tilted(Square):
    pass


class Round(Shape):
    pass


def side(shape: Shape) -> str:
    if isinstance(shape, Tilted):
        return f"tilted {shape.side}"
    if isinstance(shape, Square):
        return f"square {shape.side}"
    return "none" if not isinstance(shape, Round) else "round"


def maybe(shape: Shape | None) -> bool:
    return isinstance(shape, Square)


def both(value: Shape | int | str) -> str:
    if isinstance(value, (Square, int)):
        return "square or int"
    return "rest"


def width(value: Square | Round | int) -> int:
    if isinstance(value, Tilted):
        return value.side * 10
    return value if isinstance(value, int) else 0


def grown(value: Shape | int) -> str:
    if isinstance(value, Square):
        return f"{value.name} {value.side + 1}"
    return "no"


shapes = [Shape("s"), Square(2), Tilted(3), Round("r")]
print([side(shape) for shape in shapes])
print([maybe(shape) for shape in shapes], maybe(None))
print([both(shape) for shape in shapes], both(1), both("x"))
anything: object = shapes[2]
print(
    isinstance(anything, Shape),
    isinstance(anything, Round),
    isinstance(anything, Tilted),
)
print(
    width(Tilted(4)),
    width(Square(1)),
    width(5),
    grown(Tilted(8)),
    grown(3),
    grown(Shape("q")),
)


class Box[T]:
    def __init__(self, item: T) -> None:
        self.item = item


class Full(Box[int]):
    pass


def full(box: Box[int]) -> bool:
    return isinstance(box, Full)


class Left:
    pass


class Right:
    pass


class Both(Left, Right):
    pass


def right(one: Left) -> bool:
    return isinstance(one, Right)


def held(items: list[Left]) -> list[bool]:
    return [isinstance(one, Both) for one in items]


print(full(Box(1)), full(Full(2)), right(Left()), right(Both()), held([Left(), Both()]))


class Node:
    def __init__(self) -> None:
        self.error: Exception | None = None

    def is_key(self) -> bool:
        return isinstance(self.error, KeyError)


node = Node()
print(node.is_key())
node.error = KeyError("a")
print(node.is_key())
