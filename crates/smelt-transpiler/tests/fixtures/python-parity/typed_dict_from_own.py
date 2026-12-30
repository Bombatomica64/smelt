"""A `TypedDict` made from others of the same keys."""

from typing import TypedDict


class Point(TypedDict):
    x: int
    y: int


def moved(point: Point) -> Point:
    return {**point, "y": 7}


def main() -> None:
    point: Point = {"x": 1, "y": 2}
    copied = Point(**point)
    print(moved(point), copied, copied == point, Point(point), point)


main()
