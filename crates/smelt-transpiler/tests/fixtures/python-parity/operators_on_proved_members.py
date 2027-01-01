type Num = int | float


def half(value: Num) -> float:
    return value * 0.5


def opt(value: int | float | None) -> float:
    if value is not None:
        return value * 0.5
    return 0.0


def wide(value: int | float | str) -> float:
    if isinstance(value, (int, float)):
        return value * 0.5
    return 0.0


def owide(value: int | float | str | None) -> float:
    if isinstance(value, (int, float)):
        x = value + 1
        return x * 2.0
    return 0.0


print(half(3), half(2.5), opt(3), wide(3), owide(2))
type Plain = None | bool | int | float | str | list[Plain]


def part(value: Plain) -> float:
    if isinstance(value, (int, float)):
        return value * 0.5
    return 0.0


def other(value: Plain) -> float:
    if isinstance(value, bool):
        return 9.0
    if isinstance(value, (int, float)):
        return value * 1.0
    return 0.0


print(part(3), part(2.5), part("x"), other(4), other(True), other(1.5))
