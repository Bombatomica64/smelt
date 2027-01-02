"""Related classes in one union: each pair compares as its two objects say."""

from dataclasses import dataclass


class Named:
    def __init__(self, name: str) -> None:
        self.name = name

    def __eq__(self, other: object) -> bool:
        return isinstance(other, Named) and self.name == other.name

    def __hash__(self) -> int:
        return hash(self.name)


class Aged:
    def __init__(self, age: int) -> None:
        self.age = age


class Person(Named, Aged):
    def __init__(self, name: str, age: int) -> None:
        Named.__init__(self, name)
        Aged.__init__(self, age)


class Child(Person):
    def __eq__(self, other: object) -> bool:
        return isinstance(other, Person) and self.age == other.age

    def __hash__(self) -> int:
        return hash(self.age)


class Pet(Named):
    pass


class Loner(Named):
    def __eq__(self, other: object) -> bool:
        return False

    def __hash__(self) -> int:
        return 0


@dataclass
class Point:
    x: int


@dataclass
class Pixel(Point):
    colour: str


type Someone = Person | Pet | None
type Anyone = Person | Child | int


def same(one: list[Someone], two: list[Someone]) -> bool:
    return one == two


def places(people: list[Anyone], sought: Anyone) -> list[int]:
    return [people.index(sought) if sought in people else -1, people.count(sought)]


def beside(one: dict[str, Loner | Pet], two: dict[str, Loner | Pet]) -> bool:
    return one == two


def drawn(one: tuple[Point | Pixel, int], two: tuple[Point | Pixel, int]) -> bool:
    return one == two


def mixed(one: list[Person | Pet], two: list[Child | Pet]) -> bool:
    return one == two


def direct(one: Loner | Pet, two: Loner | Pet) -> bool:
    return one == two


print(
    same([Person("a", 1), None], [Pet("a"), None]),
    same([Pet("a")], [Person("b", 1)]),
    same([None], [Pet("a")]),
)
people: list[Anyone] = [Child("c", 3), 3, Person("d", 4)]
print(
    places(people, Person("d", 3)),
    places(people, Child("d", 4)),
    places(people, 3),
    places(people, Person("e", 9)),
)
loner = Loner("l")
print(
    beside({"k": loner}, {"k": loner}),
    beside({"k": loner}, {"k": Pet("l")}),
    beside({"k": Pet("l")}, {"k": Pet("l")}),
)
print(
    direct(loner, loner),
    direct(loner, Pet("l")),
    direct(Pet("l"), loner),
    direct(Pet("l"), Pet("l")),
)
print(
    drawn((Point(1), 2), (Point(1), 2)),
    drawn((Point(1), 2), (Pixel(1, "r"), 2)),
    drawn((Pixel(1, "r"), 2), (Pixel(1, "r"), 2)),
)
print(
    mixed([Person("p", 5)], [Child("q", 5)]),
    mixed([Pet("p")], [Pet("p")]),
    mixed([Person("p", 5)], [Pet("p")]),
)
