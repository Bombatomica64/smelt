"""The members of an `IntEnum`: their text, their order, the lookups of the class."""

from enum import IntEnum


class Level(IntEnum):
    LOW = 1
    MID = 3
    HIGH = 5


def number(n: int) -> int:
    return n + 1


def named(x: Level) -> str:
    return x.name + str(x.value)


print(named(Level.LOW))


def after(x: Level) -> int:
    return x + 1


print(after(Level.LOW), Level.HIGH + Level.LOW, number(Level.HIGH))


def tested(x: Level) -> bool:
    return x == Level.LOW or x > 3 or x in (5, 6)


print(tested(Level.LOW), tested(Level.HIGH), Level.LOW < Level.HIGH, Level.LOW == 1)


for level in Level:
    print(level, repr(level), f"{level}", level.name)


print([Level.LOW], {Level.LOW: "a"}, (Level.HIGH, 1))


print(Level(5), Level(5).name, len(Level))


try:
    print(Level(9))
except ValueError as error:
    print(error)


low = Level.LOW
print(isinstance(low, int), isinstance(low, Level), low is Level.LOW, sorted([Level.HIGH, Level.LOW]))


names: dict[Level, str] = {Level.LOW: "low", Level.HIGH: "high"}
print(names[Level.LOW], names[Level(5)], max(names))


print(
    Level["LOW"].value,
    int(Level.HIGH),
    float(Level.HIGH),
    bool(Level.LOW),
    hash(Level.LOW) == hash(1),
    [10, 20, 30][Level.LOW],
)


def matched(x: Level) -> str:
    match x:
        case Level.LOW:
            return "l"
        case _:
            return "o"


print(matched(Level.LOW), matched(Level.HIGH))


class Code(IntEnum):
    OK = 1
    ALSO = 1
    TWO = 2


print(
    Level.LOW == Code.OK,
    Level.LOW is Code.OK,
    Level.LOW != Code.TWO,
    Code.ALSO,
    repr(Code.ALSO),
    len(Code),
    Code["ALSO"].name,
    Level.HIGH > Code.TWO,
    Level.LOW < 2 < Level.HIGH,
)
for name in ["LOW", "NOPE"]:
    try:
        print(repr(Level[name]))
    except KeyError as error:
        print("KeyError", error)
try:
    Level(2)
except ValueError as error:
    print(error)
print(Level(Level.HIGH) is Level.HIGH, Level(5).value, not Level.LOW, Level.LOW or 7, Level.LOW and 7)
