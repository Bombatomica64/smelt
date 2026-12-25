class Shape:
    def __init__(self, n: int) -> None:
        self.n = n

    def clone(self) -> "Shape":
        return Shape(self.n)

    def twin(self) -> "Shape":
        return self.clone()

    def name(self) -> str:
        return "shape"


class Square(Shape):
    def clone(self) -> "Square":
        return Square(self.n + 1)

    def name(self) -> str:
        return "square"


def twins(s: Shape) -> str:
    t = s.twin()
    return t.name() + str(t.n)


print(twins(Shape(1)), twins(Square(1)))
print(Square(5).twin().name())
