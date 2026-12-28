class Shape:
    def __init__(self, side: int) -> None:
        self.side = side


class Square(Shape):
    def __init__(self, side: int) -> None:
        super().__init__(side)
        self.edge = side


def widest(first: Shape, second: Shape) -> Shape:
    return first if first.side >= second.side else second


best = widest(Square(2), Shape(1))
if isinstance(best, Square):
    best.edge = 5
    print(best.edge)
shapes: list[Shape] = [best, Shape(3)]
print({shape.edge for shape in shapes if isinstance(shape, Square)})
print([shape.edge if isinstance(shape, Square) else 0 for shape in shapes])


def edges(given: list[Shape]) -> list[Square]:
    return [shape for shape in given if isinstance(shape, Square)]


print(len(edges(shapes)), edges(shapes)[0].edge)
found = [shape for shape in shapes if isinstance(shape, Square)]
print(found[0].edge)
