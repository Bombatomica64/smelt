"""Enum members through `:=`, chained assignment, containers filled later and patterns."""

from enum import IntEnum, StrEnum


class Color(StrEnum):
    RED = "red"
    BLUE = "blue"


class Level(IntEnum):
    LOW = 1
    HIGH = 2


def pick(flag: bool) -> str:
    return Color.RED if flag else "plain"


def walrus(flag: bool) -> None:
    if isinstance(found := pick(flag), Color):
        print("member", found.name, repr(found))
    else:
        print("text", found)


def chained(flag: bool) -> None:
    first = second = pick(flag)
    print(isinstance(first, Color), isinstance(second, Color), first == second)


def filled() -> None:
    names = []
    names.append(Color.RED)
    names.append(Color.BLUE)
    print([name.value for name in names], isinstance(names[0], Color))
    levels = {}
    levels["a"] = Level.HIGH
    print(levels["a"], repr(levels["a"]), levels["a"] + 1)


def shape(value: str | list[str]) -> str:
    match value:
        case Color.RED:
            return "red member or text"
        case str() as text:
            return f"text {text}"
        case [first, *rest]:
            return f"{first} and {len(rest)}"
        case _:
            return "nothing"


def level(value: int | list[int]) -> str:
    match value:
        case Level.LOW:
            return "low"
        case int(number):
            return f"int {number}"
        case [int(one)]:
            return f"one {one}"
        case _:
            return "many"


for flag in (True, False):
    walrus(flag)
    chained(flag)
filled()
print(shape(Color.RED), shape("red"), shape("x"), shape(["a", "b"]), shape([]))
print(level(1), level(Level.LOW), level(5), level([3]), level([1, 2]))
