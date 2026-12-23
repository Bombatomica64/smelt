"""A subclass instance keeps its own fields in a slot of its base class."""

from collections.abc import Callable, Iterator


class Shape:
    def __init__(self, name: str) -> None:
        self.name = name


class Circle(Shape):
    def __init__(self, name: str, radius: int) -> None:
        super().__init__(name)
        self.radius = radius


def radius_of(shape: Shape) -> int:
    if isinstance(shape, Circle):
        return shape.radius
    return -1


# A variable alone.
def in_a_variable() -> int:
    shape: Shape = Circle("variable", 1)
    return radius_of(shape)


# Each class below reaches its base through one kind of slot only.
class ItemBase:
    def __init__(self, n: int) -> None:
        self.n = n


class Item(ItemBase):
    def __init__(self, n: int, extra: int) -> None:
        super().__init__(n)
        self.extra = extra


def item_extra(item: ItemBase) -> int:
    return item.extra if isinstance(item, Item) else -1


def in_a_list() -> list[int]:
    items: list[ItemBase] = [ItemBase(0), Item(1, 10)]
    items.append(Item(2, 20))
    items.insert(0, Item(3, 30))
    items[1] = Item(4, 40)
    items.extend([Item(5, 50)])
    return [item_extra(item) for item in items]


class EntryBase:
    def __init__(self, n: int) -> None:
        self.n = n


class Entry(EntryBase):
    def __init__(self, n: int, extra: int) -> None:
        super().__init__(n)
        self.extra = extra


def entry_extra(entry: EntryBase) -> int:
    return entry.extra if isinstance(entry, Entry) else -1


def in_a_dict() -> list[int]:
    entries: dict[str, EntryBase] = {"a": Entry(1, 10), "b": EntryBase(2)}
    entries["c"] = Entry(3, 30)
    entries.setdefault("d", Entry(4, 40))
    return [entry_extra(entry) for entry in entries.values()]


class PairBase:
    def __init__(self, n: int) -> None:
        self.n = n


class Pair(PairBase):
    def __init__(self, n: int, extra: int) -> None:
        super().__init__(n)
        self.extra = extra


def in_a_tuple() -> int:
    pair: tuple[PairBase, int] = (Pair(1, 10), 2)
    first = pair[0]
    return first.extra if isinstance(first, Pair) else -1


class HeldBase:
    def __init__(self, n: int) -> None:
        self.n = n


class Held(HeldBase):
    def __init__(self, n: int, extra: int) -> None:
        super().__init__(n)
        self.extra = extra


class Holder:
    def __init__(self, held: HeldBase) -> None:
        self.held = held


def in_a_field() -> int:
    held = Holder(Held(1, 10)).held
    return held.extra if isinstance(held, Held) else -1


class MadeBase:
    def __init__(self, n: int) -> None:
        self.n = n


class Made(MadeBase):
    def __init__(self, n: int, extra: int) -> None:
        super().__init__(n)
        self.extra = extra


def make(n: int) -> MadeBase:
    return Made(n, n * 10)


def returned() -> int:
    made = make(1)
    return made.extra if isinstance(made, Made) else -1


class OptionalBase:
    def __init__(self, n: int) -> None:
        self.n = n


class OptionalSub(OptionalBase):
    def __init__(self, n: int, extra: int) -> None:
        super().__init__(n)
        self.extra = extra


def optional_extra(value: OptionalBase) -> int:
    return value.extra if isinstance(value, OptionalSub) else -1


def through_an_optional(value: OptionalBase | None) -> int:
    if value is None:
        return optional_extra(OptionalSub(1, 10))
    return optional_extra(value)


class UnionBase:
    def __init__(self, n: int) -> None:
        self.n = n


class UnionSub(UnionBase):
    def __init__(self, n: int, extra: int) -> None:
        super().__init__(n)
        self.extra = extra


def union_extra(value: UnionBase) -> int:
    return value.extra if isinstance(value, UnionSub) else -1


def through_a_union(value: UnionBase | str) -> int:
    if isinstance(value, str):
        return -1
    return union_extra(value)


class CallbackBase:
    def __init__(self, n: int) -> None:
        self.n = n


class CallbackSub(CallbackBase):
    def __init__(self, n: int, extra: int) -> None:
        super().__init__(n)
        self.extra = extra


def callback_extra(value: CallbackBase) -> int:
    return value.extra if isinstance(value, CallbackSub) else -1


def through_a_callback(read: Callable[[CallbackBase], int]) -> int:
    return read(CallbackSub(1, 10))


class YieldedBase:
    def __init__(self, n: int) -> None:
        self.n = n


class Yielded(YieldedBase):
    def __init__(self, n: int, extra: int) -> None:
        super().__init__(n)
        self.extra = extra


def yields() -> Iterator[YieldedBase]:
    yield YieldedBase(0)
    value: YieldedBase = Yielded(1, 10)
    yield value


def yielded() -> list[int]:
    return [value.extra if isinstance(value, Yielded) else -1 for value in yields()]


# A base method hands out `self`, which is the subclass's instance.
class Node:
    def __init__(self, n: int) -> None:
        self.n = n

    def listed(self) -> "list[Node]":
        return [self]


class Leaf(Node):
    def __init__(self, n: int, extra: int) -> None:
        super().__init__(n)
        self.extra = extra


def through_self() -> int:
    node = Leaf(1, 10).listed()[0]
    return node.extra if isinstance(node, Leaf) else -1


# Two levels: the middle class's field and the last one's both stay.
class Low:
    def __init__(self, a: int) -> None:
        self.a = a


class Middle(Low):
    def __init__(self, a: int, b: int) -> None:
        super().__init__(a)
        self.b = b


class High(Middle):
    def __init__(self, a: int, b: int, c: int) -> None:
        super().__init__(a, b)
        self.c = c


def levels(low: Low) -> str:
    if isinstance(low, High):
        return f"{low.a} {low.b} {low.c}"
    if isinstance(low, Middle):
        return f"{low.a} {low.b}"
    return f"{low.a}"


# The printed text is the instance's own.
class Point:
    def __init__(self, x: int) -> None:
        self.x = x

    def __repr__(self) -> str:
        return f"Point({self.x})"


class Point3(Point):
    def __init__(self, x: int, z: int) -> None:
        super().__init__(x)
        self.z = z

    def __repr__(self) -> str:
        return f"Point3({self.x}, {self.z})"


def printed() -> None:
    point: Point = Point3(1, 3)
    points: list[Point] = [Point(1), Point3(1, 2)]
    print(point, points, f"{point}")


# One object behind both names.
def shared() -> None:
    circle = Circle("one", 1)
    shape: Shape = circle
    shapes: list[Shape] = [circle]
    shape.name = "two"
    circle.radius = 7
    print(circle.name, radius_of(shape), radius_of(shapes[0]), shape is circle, shapes[0] is shape)
    shapes[0].name = "three"
    print(circle.name, shape.name)


print(in_a_variable(), radius_of(Circle("argument", 2)), radius_of(Shape("plain")))
print(in_a_list())
print(in_a_dict())
print(in_a_tuple(), in_a_field(), returned())
print(through_an_optional(None), through_an_optional(OptionalBase(1)))
union_value: UnionBase = UnionSub(1, 10)
print(through_a_union(union_value), through_a_union("text"))
print(through_a_callback(callback_extra), yielded(), through_self())
print(levels(High(1, 2, 3)), levels(Middle(4, 5)), levels(Low(6)))
printed()
shared()
