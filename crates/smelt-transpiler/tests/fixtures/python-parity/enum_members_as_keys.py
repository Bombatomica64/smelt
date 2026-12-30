from enum import IntEnum, StrEnum


class Level(IntEnum):
    LOW = 1
    HIGH = 2


class Color(StrEnum):
    RED = "red"
    BLUE = "blue"


def told(xs: set[int], by: dict[int, str], n: int) -> None:
    print(
        sorted(xs),
        n in xs,
        by.get(n),
        by[2],
        len({n, 2}),
        [isinstance(x, Level) for x in sorted(xs)],
        xs == {1, 2},
        by == {2: "b"},
    )
    by[n] = "new"
    xs.add(2)
    xs.discard(n)
    print(
        by,
        xs,
        list(by),
        n in [2],
        n in (2, 3),
        [n] == [2],
        (n, 1) == (2, 1),
        [n].index(2),
        [2, n].count(2),
        n == 2.0,
    )


told({Level.HIGH, 1}, {Level.HIGH: "b"}, 2)
told({2, Level.LOW}, {2: "b"}, Level.HIGH)


def words(xs: set[str], by: dict[str, int], s: str) -> None:
    print(
        sorted(xs),
        s in xs,
        by.get(s),
        by["red"],
        len({s, "red"}),
        [isinstance(x, Color) for x in sorted(xs)],
        xs == {"red", "a"},
    )
    by[s] = 7
    xs.add("red")
    xs.discard(s)
    print(
        by,
        xs,
        s in ["red"],
        [s] == ["red"],
        (s, 1) == ("red", 1),
        {s: [1]} == {"red": [1]},
    )


words({Color.RED, "a"}, {Color.RED: 1}, "red")
words({"red", "a"}, {"red": 1}, Color.RED)


def nums(xs: set[float], x: float) -> None:
    print(
        sorted(xs),
        x in xs,
        len({x, 2.0}),
        [isinstance(y, int) for y in sorted(xs)],
        {x: 1}.get(2),
        x == 2,
    )


nums({1, 2.5}, 2)
nums({2.0, 3}, 2.0)
