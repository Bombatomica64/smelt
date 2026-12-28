"""A literal `case` compares with `==`: an `int` that holds a member or a `bool` too."""

from dataclasses import dataclass
from enum import Enum, IntEnum, StrEnum


class Level(IntEnum):
    LOW = 1
    HIGH = 2
    BELOW = -3


class Color(StrEnum):
    RED = "red"


class Plain(Enum):
    ONE = 1


@dataclass
class Point:
    n: int
    x: float


def is_level(n: int) -> bool:
    return isinstance(n, Level)


def only_literals(n: int) -> str:
    match n:
        case 1:
            word = "one"
        case 2:
            word = "two"
        case -3:
            word = "below"
        case _:
            word = "many"
    return word + ("!" if is_level(n) else "")


def without_default(n: int) -> str:
    match n:
        case 1:
            return "one"
        case 0:
            return "zero"
    return "neither"


def in_a_loop(numbers: list[int]) -> list[str]:
    words: list[str] = []
    for n in numbers:
        match n:
            case 1:
                words.append("one")
            case 2:
                continue
            case _:
                words.append("many")
                break
    return words


def singletons(n: int) -> str:
    match n:
        case True:
            return "true"
        case 1:
            return "one"
        case False:
            return "false"
        case _:
            return "other"


def alternatives(n: int) -> str:
    match n:
        case 1 | 2 if n is not True:
            return "small"
        case 1 | 5:
            return "one or five"
        case _:
            return "many"


def beyond_a_word(n: int) -> str:
    match n:
        case 36893488147419103232:
            return "wide"
        case 9223372036854775807:
            return "last"
        case _:
            return "many"


def maybe(n: int | None) -> str:
    match n:
        case 1:
            word = "one"
        case None:
            word = "none"
        case _:
            word = "many"
    return word


def either(n: int | str) -> str:
    match n:
        case 1:
            return "one"
        case "a":
            return "a"
        case _:
            return "many"


def real(x: float) -> str:
    match x:
        case 1:
            word = "one"
        case 2.5:
            word = "half"
        case _:
            word = "many"
    return word


def flag(b: bool) -> str:
    match b:
        case 1:
            return "one"
        case _:
            return "zero"


def text(s: str) -> str:
    match s:
        case "red":
            return "red"
        case 1:
            return "never"
        case _:
            return "another"


def level(n: Level) -> str:
    match n:
        case 1:
            return "low"
        case Level.HIGH:
            return "high"
        case _:
            return "else"


def plain(p: Plain) -> str:
    match p:
        case 1:
            return "its value"
        case _:
            return "no number"


def fields(p: Point) -> str:
    match p:
        case Point(n=1):
            return "first"
        case Point(n=2, x=0.5):
            return "second"
        case Point(n=n):
            return f"at {n + 0}"
    return "no point"


def main() -> None:
    numbers: list[int] = [Level.HIGH, Level.LOW, Level.BELOW, True, False, 1, 5, 2]
    print([only_literals(n) for n in numbers])
    print([without_default(n) for n in numbers])
    print(in_a_loop([Level.LOW, Level.HIGH, True, 2, 1, 7, 1]))
    print([singletons(n) for n in numbers])
    print([alternatives(n) for n in numbers])
    wide: list[int] = [2**65, 2**63 - 1, True, 2**63]
    print([beyond_a_word(n) for n in wide])
    some: list[int | None] = [Level.LOW, True, None, Level.HIGH, 1]
    print([maybe(n) for n in some])
    held: list[int | str] = [Level.LOW, True, "a", "b", Level.HIGH]
    print([either(n) for n in held])
    print([real(x) for x in [1.0, 2.5, float("nan"), 3.0]])
    print(flag(True), flag(False), text(Color.RED), text("blue"))
    print(level(Level.LOW), level(Level.HIGH), level(Level.BELOW), plain(Plain.ONE))
    print(fields(Point(Level.LOW, 0.0)), fields(Point(True, 0.0)))
    print(fields(Point(Level.HIGH, 0.5)), fields(Point(Level.HIGH, 1.0)))
    names = {1: "one", 2**65: "wide"}
    print(names[Level.LOW], names[True], names[2**65], {1, Level.LOW, True} == {1})
    print(
        Level.LOW in numbers,
        numbers.index(2),
        sorted(numbers) == [-3, 0, 1, 1, 1, 2, 2, 5],
    )


main()
