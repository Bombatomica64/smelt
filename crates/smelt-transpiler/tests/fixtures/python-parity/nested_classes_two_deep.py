from dataclasses import dataclass
from enum import Enum


class Outer:
    class Color(Enum):
        RED = 1
        BLUE = 2

    class Box[T]:
        def __init__(self, item: T) -> None:
            self.item = item

        def get(self) -> T:
            return self.item

    class Deep:
        @dataclass
        class Leaf:
            s: str


early: Outer.Deep.Leaf | None = None
color = Outer.Color.RED
colors = [Outer.Color.RED, Outer.Color.BLUE]
box = Outer.Box(3)
boxes = {"a": Outer.Box("x")}
leaf = Outer.Deep.Leaf("s")
leaves = (leaf, 1)
print(color, colors[1], box.get() + 1, boxes["a"].get(), leaf, leaves, early)
early = leaf
print(early)


def choose(flag: bool):
    if flag:
        return Outer.Deep.Leaf("t")
    return None


print(choose(True), choose(False))


class Holder:
    def __init__(self) -> None:
        self.leaf = Outer.Deep.Leaf("h")
        self.colors = [Outer.Color.BLUE]


print(Holder().leaf, Holder().colors[0].name)
