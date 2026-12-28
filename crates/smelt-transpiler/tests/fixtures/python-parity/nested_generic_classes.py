from __future__ import annotations

from typing import NamedTuple


class Outer:
    class Box[T]:
        def __init__(self, item: T) -> None:
            self.item = item

        def twin(self) -> Outer.Box[T]:
            return Outer.Box(self.item)

    class Point(NamedTuple):
        x: int
        y: int

    class Base:
        def __init__(self, n: int) -> None:
            self.n = n

        def show(self) -> str:
            return f"{type(self).__name__}:{self.n}"

    class Child(Base):
        def show(self) -> str:
            return "child " + super().show()


class Below(Outer.Base):
    pass


def unbox(box: Outer.Box[int]) -> int:
    return box.item + 1


def pick(flag: bool) -> Outer.Base:
    return Outer.Child(1) if flag else Below(2)


given = Outer.Box[int](4)
print(unbox(given), unbox(given.twin()))
point = Outer.Point(1, 2)
print(point, point.x + point.y)
shapes = [pick(True), pick(False)]
print([shape.show() for shape in shapes])
picked = pick(True)
print(isinstance(picked, Outer.Child), isinstance(picked, Below))
match picked:
    case Outer.Child(n=n):
        print("child", n)
    case _:
        print("other")
later: Outer.Box[str] = Outer.Box("s")
print(later.twin().item)
