"""`==` of dataclasses: two instances of one class, over its fields."""

from dataclasses import dataclass, field


@dataclass
class Item:
    x: int
    tags: list[str] = field(default_factory=list)


class Marked(Item):
    """Inherits `__eq__`, which compares the fields of `Item`."""


@dataclass
class More(Item):
    y: int = 2


@dataclass
class Empty:
    pass


@dataclass
class Point:
    x: int


class Named(Point):
    """Has an attribute the inherited `__eq__` does not compare."""

    def __init__(self, x: int, name: str) -> None:
        super().__init__(x)
        self.name = name


@dataclass
class Box[T]:
    value: T


@dataclass
class Labelled[T](Box[T]):
    label: str = ""


@dataclass
class Count(Box[int]):
    step: int = 1


@dataclass
class Entry:
    key: str
    hits: int = field(default=0, compare=False)
    label: str = field(default="", init=False, compare=False)

    def __post_init__(self) -> None:
        self.label = f"{self.key}/{self.hits}"


@dataclass(eq=False)
class Token:
    text: str


class Plain:
    def __init__(self, x: int) -> None:
        self.x = x


@dataclass
class Partial:
    a: int
    b: list[int] = field(default_factory=list)

    def __init__(self, a: int) -> None:
        self.a = a


def grown(item: Item) -> Item:
    item.tags.append("grown")
    return item


more: Item = More(1)
print(Item(1) == Item(1), Marked(1) == Marked(1), More(1) == More(1), more == More(1))
print(Item(1) == Marked(1), Item(1) == more, Marked(1) == more, More(1, y=3) == more)
items: list[Item] = [Item(1), Marked(1), More(1)]
print(Item(1) in items, Item(2) in items, items == [Item(1), Marked(1), More(1)])
print(items == [Marked(1), Item(1), More(1)], items.index(more), items.count(items[1]))
print(grown(Item(1)) == Item(1), grown(Item(1)) == Item(1, ["grown"]), Item(1) != Item(1))
print(Empty() == Empty(), Point(1) == Point(1))
print(Named(1, "a") == Named(1, "b"), Named(1, "a") == Named(2, "a"))

boxes: list[Box[int]] = [Box(1), Labelled(1, "a"), Count(1)]
again: list[Box[int]] = [Box(1), Labelled(1, "a"), Count(1)]
other: list[Box[int]] = [Labelled(1, "a"), Labelled(1, "b"), Count(1, 2)]
print(boxes == again, [left == right for left, right in zip(boxes, other)])
print(Labelled("t", "a") == Labelled("t", "a"), Box([1]) == Box([2]))

entry = Entry("k", 1)
print(entry == Entry("k", 2), entry != Entry("j", 1), entry.label, [entry] == [Entry("k")])
token = Token("t")
print(token == Token("t"), token == token, [token] == [token], token in [Token("t")])
point = Point(1)
print(point is Point(1), point is point, Named(1, "a") is point)
print(Point(1) == Plain(1), Point(1) != Plain(1), Plain(1) == Plain(1))

partial = Partial(1)
print(partial == partial, partial == Partial(2), partial != Partial(2))
try:
    print(partial == Partial(1))
except AttributeError as error:
    print("AttributeError:", error)
partial.b = [2]
other_partial = Partial(1)
other_partial.b = [2]
print(partial == other_partial)
