from enum import Enum, IntEnum, StrEnum, auto
from typing import Any


class Color(StrEnum):
    RED = "red"
    BLUE = auto()


class Kind(str, Enum):
    ONE = "one"
    TWO = "two"


class Size(int, Enum):
    S = 1
    L = 3


class Level(IntEnum):
    LOW = 1
    HIGH = 2


def words(color: Color) -> list[str]:
    return [
        color.upper(),
        color.title(),
        color + "!",
        "x" + color,
        color * 2,
        color[0],
        color[1:],
        color.replace("e", "a"),
        "-".join(color),
        " ".join([color, "b"]),
    ]


print(words(Color.RED), words(Color.BLUE))
print(
    " ".join(Color),
    ",".join([Color.RED, Color.BLUE]),
    len(Color.BLUE),
    "e" in Color.RED,
    [letter for letter in Color.RED],
)
print(
    Color.RED == "red",
    Color.RED != "blue",
    Color.RED < Color.BLUE,
    sorted(Color),
    max(Color.RED, Color.BLUE),
    Color("blue"),
    Color["RED"],
)
names: dict[str, int] = {"red": 1}
print(
    names[Color.RED],
    names.get(Color.BLUE),
    Color.RED in names,
    {Color.RED: 2},
    hash(Color.RED) == hash("red"),
)
print(
    str(Color.RED),
    repr(Color.RED),
    f"{Color.RED} {Color.RED:>5} {Color.RED!r}",
    "%s %r" % (Color.RED, Color.RED),
    "{}".format(Color.RED),
)
print(
    str(Kind.ONE),
    repr(Kind.ONE),
    f"{Kind.ONE} {Kind.ONE:>10}",
    Kind.ONE == "one",
    Kind.ONE + "s",
    Kind.TWO.upper(),
    Kind("two"),
    Kind.ONE.value,
)
print(
    Size.S + 1,
    str(Size.L),
    f"{Size.L} {Size.L:>8}",
    Size.L > Size.S,
    Size.L == 3,
    [10, 20, 30, 40][Size.L],
    Size(3),
)
print(
    bool(Color.RED),
    isinstance(Color.RED, str),
    isinstance(Kind.ONE, str),
    isinstance(Size.S, int),
    isinstance(Color.RED, Color),
)
print(
    "red".startswith(Color.RED),
    "a red car".count(Color.RED),
    "a red car".replace(Color.RED, Color.BLUE),
    "a,b".split(","),
)


def shown(value: Any) -> None:
    print(
        value,
        repr(value),
        isinstance(value, str),
        isinstance(value, int),
        value == "red",
        value == 1,
        f"{value} {value:>8}",
    )


for item in (Color.RED, Kind.ONE, Size.S, Level.LOW, "red", 1):
    shown(item)


def text(value: Any) -> None:
    print(
        value.upper(),
        value + "!",
        "x" + value,
        len(value),
        "e" in value,
        value in {"red": 1},
        value[0],
        [letter for letter in value],
        value < "z",
        hash(value) == hash("red"),
    )


text(Color.RED)
text(Kind.ONE)
text("red")


def plain(value: str, count: int) -> str:
    return value.upper() * count


held: Any = Color.RED
print(plain(Color.RED, Level.HIGH), plain(held, 1), plain(Kind.TWO, Size.S))
