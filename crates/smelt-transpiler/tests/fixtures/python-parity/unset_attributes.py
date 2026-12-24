"""Attributes a class declares without a value (`side: float`): an instance has
one only once something stored it, and reading it before that raises."""

from abc import ABC, abstractmethod
from collections.abc import Iterator


class Square:
    side: float

    def grow(self) -> None:
        self.side += 1.0


square = Square()
try:
    print(square.side)
except AttributeError as error:
    print(error)
try:
    square.grow()
except AttributeError as error:
    print("grow:", error)
square.side = 2.5
square.grow()
print(square.side)


# A hierarchy: the message names the class of the instance.
class Base:
    size: int

    def show(self) -> str:
        return f"size {self.size}"


class Sub(Base):
    pass


class Sized(Base):
    def __init__(self) -> None:
        self.size = 4


bases: list[Base] = [Base(), Sub(), Sized()]
for base in bases:
    try:
        print(base.show())
    except AttributeError as error:
        print(error)


# Every class with instances stores the name, so none is without it.
class Shape(ABC):
    name: str

    @abstractmethod
    def area(self) -> float: ...

    def text(self) -> str:
        return f"{self.name} {self.area()}"


class Tile(Shape):
    def __init__(self, side: float) -> None:
        self.name = "tile"
        self.side = side

    def area(self) -> float:
        return self.side * self.side


class Circle(Shape):
    name = "circle"

    def area(self) -> float:
        return 3.5


shapes: list[Shape] = [Tile(2.0), Circle()]
for shape in shapes:
    print(shape.text())


# A constructor that stores it on one path, reads it too early, or calls a
# method that does either.
class Job:
    size: int
    label: str
    level: int

    def __init__(self, size: int | None) -> None:
        self.reset()
        if size is not None:
            self.size = size
        try:
            self.label = str(100 // (size or 0))
        except ZeroDivisionError:
            print("no label")

    def reset(self) -> None:
        self.level = 3

    @property
    def double(self) -> int:
        return self.size * 2

    def __str__(self) -> str:
        return f"<{self.size}>"


class Eager:
    count: int

    def __init__(self) -> None:
        try:
            self.count = self.total() + 1
        except AttributeError as error:
            print("eager:", error)
            self.count = 1

    def total(self) -> int:
        return self.count


print(Eager().total())


def sizes(job: Job) -> Iterator[int]:
    yield 0
    yield job.size


first, second = Job(3), Job(1)
print(
    [job.size for job in sorted([first, second], key=lambda job: job.size)],
    second < first,
)
print(first, first.double, list(sizes(first)), sum(job.size for job in [first, second]))
empty = Job(None)
for step in range(6):
    try:
        if step == 0:
            print(empty.double)
        elif step == 1:
            print(str(empty))
        elif step == 2:
            print([job.size for job in (first, empty)])
        elif step == 3:
            print(sorted([first, empty], key=lambda job: job.size)[0].size)
        elif step == 4:
            print(empty.level, empty.label)
        else:
            for size in sizes(empty):
                print("size", size)
    except AttributeError as error:
        print(step, error)
empty.label = "late"
print(empty.label.upper(), {empty.label: first.size})

for job in [first, second, empty]:
    match job:
        case Job(size=1):
            print("one")
        case Job(size=n):
            print("other", n)
        case _:
            print("no size")


# None is a value like any other, and a one-item tuple stays one.
class Bag:
    items: list[int]
    names: dict[str, int]
    note: str | None
    pair: tuple[int]

    def fill(self) -> None:
        self.items = []
        self.names = {}

    def add(self, n: int) -> None:
        self.items.append(n)
        self.items[0] = n
        self.names["n"] = n


def loud(bag: Bag) -> str:
    if bag.note is not None:
        return bag.note.upper()
    return "-"


bag = Bag()
try:
    bag.add(1)
except AttributeError as error:
    print(error)
bag.fill()
bag.add(1)
bag.add(2)
bag.items += [5]
kept = bag.items
kept.append(9)
print(bag.items, len(bag.items), 9 in bag.items, bag.names)
try:
    print(loud(bag))
except AttributeError as error:
    print(error)
bag.note = None
print(bag.note, loud(bag))
bag.note = "text"
print(loud(bag))
try:
    print(bag.pair)
except AttributeError as error:
    print(error)
bag.pair = (3,)
print(bag.pair)


# An instance kept in another, and unpacking into the attributes.
class Node:
    next: "Node"
    left: int
    right: int

    def __init__(self, value: int) -> None:
        self.value = value


node = Node(1)
node.next = Node(2)
node.next.value += 5
print(node.next.value)
try:
    print(node.next.next.value)
except AttributeError as error:
    print(error)
node.next.next = node
print(node.next.next.next.value, node.next.next is node)
node.left, node.right = 1, 2
node.left, node.right = node.right, node.left
print(node.left, node.right)


class Failure(Exception):
    code: int


try:
    raise Failure("no")
except Failure as failure:
    try:
        print(failure.code)
    except AttributeError as error:
        print(failure, error)
    failure.code = 4
    print(failure.code)
