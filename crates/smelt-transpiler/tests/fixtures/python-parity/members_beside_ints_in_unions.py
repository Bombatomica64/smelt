from enum import IntEnum


class Level(IntEnum):
    LOW = 1
    HIGH = 3


def of_either(x: Level | int) -> str:
    return "member " + x.name if isinstance(x, Level) else "number"


def every(xs: list[int | Level]) -> list[str]:
    return [of_either(x) for x in xs]


kept: int = Level.HIGH
print(of_either(kept))
xs: list[int] = [Level.LOW, 2, Level.HIGH]
print([of_either(x) for x in xs])
ys: list[Level | int] = [*xs, kept]
print(every(ys), ys)
pair: tuple[int, int] = (Level.LOW, 4)
print([of_either(p) for p in pair])
