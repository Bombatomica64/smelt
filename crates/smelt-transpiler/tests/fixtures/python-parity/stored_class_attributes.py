from typing import ClassVar


class Square:
    side: float = 3.0
    made = 0
    tags: list[str] = ["plain"]

    def __init__(self) -> None:
        Square.made += 1

    def area(self) -> float:
        return self.side * self.side


class Big(Square):
    side: float = 10.0


class Huge(Big):
    pass


def side_of(shape: Square) -> float:
    return shape.side


# An instance reads its class's value until it has its own.
a = Square()
b = Square()
b.side = 1.0
print(a.side, b.side, Square.side)
Square.side = 8.0
print(a.side, b.side, Square().side, Square.side)
b.side += 1.0
a.side *= 2.0
print(a.side, b.side, Square.side, a.area(), b.area())

# A subclass's value is its own.
big, huge = Big(), Huge()
print(big.side, huge.side, side_of(big), side_of(huge), side_of(Square()))
Big.side = 11.0
print(
    big.side, huge.side, side_of(big), side_of(huge), Big.side, Huge.side, Square.side
)
huge.side = 0.5
print(side_of(huge), side_of(big), huge.area(), big.area())
shapes: list[Square] = [Square(), Big(), Huge(), b, huge]
shapes[1].side = 7.0
print([shape.side for shape in shapes])
print(Square.made, big.made)
Square.tags = ["new"]
print(big.tags, a.tags)
Square.tags.append("more")
print(huge.tags)


# One stored through the subclass alone: the base's until then.
class Limits:
    top = 5
    label: str | None = "base"
    names: ClassVar[list[str]] = []

    def text(self) -> str:
        return f"{self.top} {self.label}"


class Tight(Limits):
    pass


class Tighter(Tight):
    top = 1


loose, tight, tighter = Limits(), Tight(), Tighter()
print(loose.text(), tight.text(), tighter.text())
Limits.top = 6
print(loose.text(), tight.text(), tighter.text(), Tight.top)
Tight.top = 3
print(loose.text(), tight.text(), tighter.text(), Tight.top)
Limits.top = 60
Tight.top += 1
Tighter.top -= 4
print(Limits.top, Tight.top, Tighter.top, loose.text(), tight.text(), tighter.text())
Tight.label = None
print(loose.text(), tight.text(), tighter.text())
Limits.label = "late"
Tighter.label = "own"
print(loose.text(), tight.text(), tighter.text())
