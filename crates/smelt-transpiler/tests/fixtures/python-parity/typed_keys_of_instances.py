from dataclasses import dataclass


class Plain:
    def __init__(self, name: str) -> None:
        self.name = name


class Named:
    def __init__(self, name: str) -> None:
        self.name = name

    def __eq__(self, other: object) -> bool:
        return isinstance(other, Named) and self.name == other.name

    def __hash__(self) -> int:
        return hash(self.name)


@dataclass(frozen=True)
class Point:
    x: float
    y: float


@dataclass(frozen=True)
class Edge:
    start: Point
    end: Point | None


class Above(Plain):
    pass


@dataclass
class Loose:
    x: int


def main() -> None:
    first, second = Plain("a"), Plain("a")
    plain: set[Plain] = {first, second, first, Above("b")}
    print(len(plain), first in plain, Plain("a") in plain)
    named: dict[Named, int] = {Named("a"): 1}
    named[Named("a")] = 2
    named[Named("b")] = 3
    print(len(named), named[Named("a")], named.get(Named("c")))
    points: set[Point] = {Point(0.0, 1.0), Point(-0.0, 1.0), Point(1.0, 1.0)}
    print(len(points), Point(1.0, 1.0) in points)
    edges: dict[Edge, str] = {Edge(Point(0.0, 0.0), None): "open"}
    edges[Edge(Point(0.0, 0.0), Point(1.0, 1.0))] = "closed"
    print(edges[Edge(Point(-0.0, 0.0), None)], len(edges))
    either: set[Point | str] = {Point(1.0, 2.0), "a", Point(1.0, 2.0)}
    print(len(either), "a" in either, "b" in either, Point(1.0, 2.0) in either)
    try:
        loose: set[Loose] = {Loose(1)}
        print(len(loose))
    except TypeError as error:
        print(error)
    try:
        held: dict[tuple[int, Loose], int] = {(1, Loose(1)): 1}
        print(len(held))
    except TypeError as error:
        print(error)


main()
