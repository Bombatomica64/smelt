from enum import IntEnum, StrEnum


def f(c: bool, n: int) -> None:
    print(c or 3, c or n, True if c else 3, (c and n), n or c, c or 2.5)
    x = c or n
    print(x, x + 1)


f(True, 3)
f(False, 0)


class Level(IntEnum):
    NONE = 0
    LOW = 1


class Color(StrEnum):
    RED = "red"


def g(level: Level, n: int, color: Color, text: str) -> None:
    x = level or n
    print(
        x,
        repr(x),
        x + 1,
        x == 1,
        n or level,
        repr(n or level),
        max(x, 2),
        [10, 11, 12, 13, 14, 15][x],
    )
    y = color or text
    print(
        y,
        repr(y),
        y.upper(),
        len(y),
        repr(text or color),
        {y: 1}["red"] if y == "red" else 0,
    )
    z: int = level or n
    print(z + 1, z * 2)
    items = [level, Level.NONE]
    print(list(filter(None, items)), list(filter(lambda pair: pair[1:], [[1], [1, 2]])))


g(Level.LOW, 5, Color.RED, "blue")
g(Level.NONE, 5, Color.RED, "")
