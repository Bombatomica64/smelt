from typing import Protocol


class Point:
    def __init__(self, x: int) -> None:
        self.x = x


class HasPoint(Protocol):
    point: Point
    tags: list[str]
    count: int


class Sized(HasPoint, Protocol):
    size: float


class Stored:
    def __init__(self) -> None:
        self.point: Point = Point(1)
        self.tags: list[str] = ["a"]
        self.count: int = 0
        self.size: float = 1.5


class Computed:
    def __init__(self) -> None:
        self.kept: Point = Point(5)
        self.words: list[str] = []
        self.seen: list[int] = []

    @property
    def point(self) -> Point:
        return self.kept

    @point.setter
    def point(self, value: Point) -> None:
        self.kept = Point(value.x * 100)

    @property
    def tags(self) -> list[str]:
        return self.words

    @tags.setter
    def tags(self, value: list[str]) -> None:
        self.words = value

    @property
    def count(self) -> int:
        return len(self.seen)

    @count.setter
    def count(self, value: int) -> None:
        self.seen.append(value)

    @property
    def size(self) -> float:
        return 0.5

    @size.setter
    def size(self, value: float) -> None:
        raise ValueError(f"no {value}")


def move(thing: HasPoint) -> str:
    thing.point.x += 1
    thing.tags.append("z")
    thing.count += 1
    thing.count = thing.count + 5
    first = thing.point.x
    thing.point = Point(7)
    return f"{first} {thing.point.x} {thing.tags} {thing.count}"


def grow(thing: Sized) -> str:
    try:
        thing.size = thing.size * 2
    except ValueError as error:
        return f"{error} {thing.size}"
    return f"{thing.size} {move(thing)}"


stored, computed = Stored(), Computed()
print(move(stored), "|", move(computed))
print(grow(stored), "|", grow(computed))
print(stored.point.x, stored.count, computed.seen)
things: list[HasPoint] = [stored, computed]
print([thing.count for thing in things])
