class Shape:
    count: int = 0

    def __init__(self) -> None:
        self.n = 1

    @classmethod
    def label(cls) -> str:
        return "shape"

    @classmethod
    def describe(cls) -> str:
        return "<" + cls.label() + ">"

    @classmethod
    def make(cls) -> "Shape":
        return cls()

    @staticmethod
    def sides() -> int:
        return 0

    def area(self) -> int:
        return 1

    def show(self) -> str:
        return self.label()

    def twin(self) -> str:
        return type(self).label()


class Square(Shape):
    @classmethod
    def label(cls) -> str:
        return "square"

    @staticmethod
    def sides() -> int:
        return 4

    def area(self) -> int:
        return 2


print(Square.describe(), Square().describe())
print(Square.make().area(), Square().show(), Square().twin())
print(Square().sides(), Square().label(), Square.sides())
print(Square.count, Square().count)
shape: Shape = Square()
print(shape.make().area(), type(shape).label())
