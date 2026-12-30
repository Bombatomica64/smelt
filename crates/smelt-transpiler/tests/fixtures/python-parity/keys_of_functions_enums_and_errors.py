from collections.abc import Callable
from enum import Enum, IntEnum


class Level(IntEnum):
    LOW = 1
    HIGH = 2


class Color(Enum):
    RED = "red"
    BLUE = "blue"


def one() -> int:
    return 1


def two() -> int:
    return 2


type Step = Callable[[], int]


# A list of functions compares its items.
def same(left: list[Step] | int, right: list[Step] | int) -> bool:
    return left == right


def main() -> None:
    calls: set[Callable[[], int]] = {one, two, one}
    print(len(calls), one in calls)
    either: set[Callable[[], int] | int] = {one, 1, one, 2}
    print(len(either), one in either, two in either, 2 in either)
    levels: dict[Level | int, str] = {Level.LOW: "low"}
    levels[1] = "one"
    print(levels[Level.LOW], len(levels))
    colors: set[Color] = {Color.RED, Color.BLUE, Color.RED}
    print(len(colors), Color.RED in colors)
    named: dict[Color, int] = {Color.RED: 1}
    named[Color.RED] += 1
    print(named[Color.RED])
    errors: set[ValueError | int] = set()
    error = ValueError("x")
    errors.add(error)
    errors.add(error)
    errors.add(ValueError("x"))
    errors.add(1)
    print(len(errors), error in errors)
    print(same([one], [one]), same([one], [two]), same(1, [one]))


main()
