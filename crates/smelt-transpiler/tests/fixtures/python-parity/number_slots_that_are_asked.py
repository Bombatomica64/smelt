from enum import IntEnum


class Level(IntEnum):
    LOW = 1
    HIGH = 2


def told(value: int) -> str:
    if isinstance(value, bool):
        return "bool"
    return "number"


def shown(value: int) -> str:
    return f"{value}"


def compared(x: int | Level, y: int | float) -> None:
    print(
        x,
        y,
        isinstance(x, Level),
        isinstance(y, int),
        x == 2,
        y == 2,
        [x] == [y],
        x < y,
    )


def uses(value: int | float) -> float:
    return (
        value * 2
        + value / 2
        + value**2
        - abs(value)
        + round(value, 1)
        + max(value, 1.5)
    )


def doubled(value: int) -> int:
    return value * 2


def last(values: list[int]) -> int:
    found = 0
    for value in values:
        found = value
    return found


def main() -> None:
    items: list[int] = [True, 2]
    print(told(True), told(1), told(items[0]), told(items[1]), shown(True), items)
    compared(1, 2.5)
    compared(Level.HIGH, 2)
    print(uses(2), uses(2.5), doubled(Level.HIGH), doubled(4))
    n = last([1, Level.HIGH])
    print(repr(n), isinstance(n, Level), repr(last([1])))


main()
