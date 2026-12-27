"""A member of an `IntEnum` wherever an `int` goes."""

from enum import IntEnum


class Level(IntEnum):
    LOW = 1
    MID = 3
    HIGH = 5


def f(x: int = Level.LOW, y: float = Level.HIGH) -> str:
    return f"{x} {y + 0.5}"


LIMIT = Level.HIGH
TOTAL: int = Level.MID


def size() -> int:
    return Level.HIGH


print(f(), f(Level.MID), LIMIT + 1, TOTAL, size())


def code(n: int) -> str:
    match n:
        case Level.LOW:
            return "low"
        case Level.HIGH | Level.MID:
            return "more"
        case _:
            return "none"


print(
    [code(n) for n in range(6)],
    [n == Level.LOW for n in range(3)],
    3 in [Level.LOW, Level.MID],
    Level.MID in [1, 3],
    Level.MID in (1, 3),
)


xs: list[int] = [Level.LOW, Level.HIGH]
xs.append(Level.MID)
d: dict[int, str] = {Level.LOW: "a"}
d[Level.HIGH] = "b"
print(
    d[1],
    d[Level.HIGH],
    sum(xs),
    max(xs),
    sorted(xs)[0] + 1,
    sum([Level.LOW, Level.HIGH]),
    max(Level.LOW, Level.HIGH),
    min(Level.HIGH, 2),
    abs(Level.LOW),
    divmod(Level.HIGH, 2),
    pow(Level.HIGH, 2),
    round(Level.HIGH),
    chr(60 + Level.HIGH),
    hex(Level.HIGH),
    bin(Level.MID),
)


print(
    f"{Level.HIGH:03d} {Level.HIGH!r} {Level.HIGH!s} {Level.HIGH}",
    "%d %s %r" % (Level.LOW, Level.MID, Level.HIGH),
    "{} {:>4}".format(Level.LOW, Level.MID),
    str(Level.HIGH) + "!",
    format(Level.HIGH, "05d"),
    format(Level.HIGH),
)


def opt(x: int | None) -> str:
    return "none" if x is None else str(x)


def either(x: int | str) -> str:
    return str(x)


def anything(x: object) -> str:
    return f"{x} {x == 1} {isinstance(x, int)} {isinstance(x, Level)} {isinstance(x, str)}"


print(opt(Level.LOW), either(Level.MID), anything(Level.LOW), anything(Level.HIGH), anything(1))


def label(x: Level | None) -> str:
    if x is None:
        return "none"
    return x.name if x > 1 else "small"


names = ["a", "b", "c", "d", "e", "f"]
print(
    label(None),
    label(Level.LOW),
    label(Level.HIGH),
    names[Level.LOW],
    names[Level.LOW : Level.HIGH],
    names[-Level.LOW],
    "ab" * Level.MID,
    [0] * Level.MID,
)
table: dict[Level, int] = {level: level * 2 for level in Level}
print(table, table[Level.HIGH], Level.LOW in table, sorted(table), list(range(Level.LOW, Level.HIGH, 2)))
