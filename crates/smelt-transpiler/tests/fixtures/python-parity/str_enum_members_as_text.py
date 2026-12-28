from enum import IntEnum, StrEnum


class Level(IntEnum):
    LOW = 1
    HIGH = 2


class Color(StrEnum):
    RED = "red"
    BLUE = "blue"


def told(value: int | Level) -> str:
    if isinstance(value, Level):
        return f"level {value.name} {value}"
    return f"number {value}"


def uses(value: int | Level, items: list[int | Level]) -> int:
    total = value + 1
    total += value
    if value > 1 and value == 2 and value in items:
        total *= value
    return (
        total
        + sum(items)
        + max(items)
        + [1, 2, 3, 4][value]
        + -value
        + abs(value)
        + value // 2
    )


def shown(value: int | Level) -> None:
    print(
        value,
        repr(value),
        str(value),
        f"{value:03d} {value!r}",
        type(value).__name__,
        [value],
        bool(value),
        hash(value),
    )


def colored(value: str | Color) -> str:
    if isinstance(value, Color):
        return "color " + value.name
    return "text " + value


def text(value: str | Color) -> None:
    print(
        value,
        repr(value),
        value.upper(),
        value + "!",
        "x" + value,
        len(value),
        value == "red",
        value in {"red": 1},
        f"{value:>5}",
        [value],
        value[0],
        sorted([value, "a"]),
    )


print(told(Level.HIGH), told(2))
print(uses(Level.HIGH, [Level.LOW, 2]), uses(2, [1, 2]))
shown(Level.HIGH)
shown(2)
print(colored(Color.RED), colored("red"))
text(Color.RED)
text("red")
for number in range(Level.HIGH):
    print(number)
