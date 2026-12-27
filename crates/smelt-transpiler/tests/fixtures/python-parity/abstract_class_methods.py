from abc import ABC, abstractmethod


class Shape(ABC):
    @classmethod
    @abstractmethod
    def unit(cls) -> "Shape":
        ...

    @classmethod
    def pair(cls) -> "list[Shape]":
        return [cls.unit(), cls.unit()]

    @abstractmethod
    def area(self) -> float:
        ...

    @staticmethod
    def check(n: float) -> bool:
        return n > 0


class Square(Shape):
    def __init__(self, side: float) -> None:
        self.side = side

    @classmethod
    def unit(cls) -> "Square":
        return cls(1.0)

    def area(self) -> float:
        return self.side**2


class Big(Square):
    def area(self) -> float:
        return 100.0

    @staticmethod
    def check(n: float) -> bool:
        return n > 10


class Left:
    @classmethod
    def who(cls) -> str:
        return "left " + cls.__name__


class Both(Left, Big):
    def __init__(self) -> None:
        super().__init__(3.0)


print([s.area() for s in Square.pair()], [s.area() for s in Big.pair()])
shapes: list[Shape] = [Square(2.0), Big(3.0), Both()]
print([s.check(5) for s in shapes], [s.unit().area() for s in shapes[:2]])
print(Both.who(), Left.who(), Both().who())
