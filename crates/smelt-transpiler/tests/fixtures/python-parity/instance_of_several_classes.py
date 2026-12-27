class Shape:
    pass


class Square(Shape):
    pass


class Circle(Shape):
    pass


class Flat(Shape):
    pass


def round_or_square(shape: Shape) -> bool:
    return isinstance(shape, (Square, Circle))


def mixed(item: Shape | int | str) -> str:
    if isinstance(item, (Square, Circle, int)):
        return "yes"
    return "no"


print([round_or_square(s) for s in [Shape(), Square(), Circle(), Flat()]])
print([mixed(s) for s in [Shape(), Square(), Circle(), 1, "x"]])
