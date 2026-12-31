from typing import TypedDict


class Point(TypedDict):
    x: int
    y: int


def main() -> None:
    first: Point = {"x": 1, "y": 2}
    rows: list[Point] = [first]
    wanted: Point = {"y": 2, "x": 1}
    print(rows.index(wanted), rows.count(wanted))
    rows.remove(wanted)
    print(len(rows))


main()
