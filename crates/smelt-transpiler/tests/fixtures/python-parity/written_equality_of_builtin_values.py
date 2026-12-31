from enum import Enum, IntEnum
from typing import Any, NamedTuple


# What the `__eq__` of a named tuple or an `IntEnum` declines, the tuple or the number answers.
class Pair(NamedTuple):
    a: int

    def __eq__(self, other: object) -> bool:
        if isinstance(other, Pair):
            return self.a % 2 == other.a % 2
        return NotImplemented

    def __hash__(self) -> int:
        return self.a % 2


class Plain(NamedTuple):
    a: int


class Level(IntEnum):
    LOW = 1
    HIGH = 2

    def __eq__(self, other: object) -> bool:
        if isinstance(other, Level):
            return True
        return NotImplemented

    def __hash__(self) -> int:
        return 1


# A member of an `Enum` is no other value, so what it declines is not equal.
class Tone(Enum):
    RED = 1
    BLUE = 2

    def __eq__(self, other: object) -> bool:
        if not isinstance(other, Tone):
            return NotImplemented
        return True

    def __hash__(self) -> int:
        return 1


print(Pair(2) == Pair(4), Pair(2) == (2,), (2,) == Pair(2), Pair(2) == (4,), (4,) != Pair(2))
print(Pair(2) == Plain(2), Plain(4) == Pair(2))
print(Level.LOW == Level.HIGH, Level.LOW == 1, 1 == Level.LOW, Level.LOW == 2, 2 != Level.LOW)
print(Tone.RED == Tone.BLUE, Tone.RED == 1, Tone.RED != Tone.BLUE, Tone.RED is Tone.BLUE, Tone.RED is Tone.RED)
tones = {Tone.RED: "x"}
print(Tone.BLUE in tones, tones[Tone.BLUE], [Tone.RED].index(Tone.BLUE))
levels = [Level.LOW]
print(Level.HIGH in levels, 1 in levels, Level.HIGH in [1, 2])


def same(x: Any, y: Any) -> bool:
    return x == y


print(same(Pair(2), Pair(4)), same(Pair(2), (2,)), same((4,), Pair(2)))
print(same(Level.LOW, 1), same(Level.LOW, Level.HIGH), same(Tone.RED, Tone.BLUE), same(Tone.RED, 1))


def held(x: Pair | int, y: tuple[int] | Pair) -> bool:
    return x == y


print(held(Pair(2), (2,)), held(Pair(2), Pair(4)), held(Pair(2), (4,)), held(2, (2,)))
print(Tone.RED, repr(Tone.BLUE), Tone(2), Tone["RED"].value, [tone.name for tone in Tone])


# The same with an `__eq__` that says `False`, or takes a value of another type for equal.
class Never(NamedTuple):
    a: int

    def __eq__(self, other: object) -> bool:
        return False


class Color(Enum):
    RED = 1
    BLUE = 2

    def __eq__(self, other: object) -> bool:
        return isinstance(other, Color) or other == self.value

    def __hash__(self) -> int:
        return 1


rows: list[Never | int] = [3, Never(2)]
print(Never(2) in rows, 3 in rows, Never(2) == Never(2), Never(2) == (2,))
print(Color.RED == Color.BLUE, Color.RED == 1, 2 == Color.RED, Color.RED in [Color.BLUE])


class Loose(Enum):
    ONE = 1
    TWO = 2

    def __eq__(self, other: object) -> bool:
        return True

    def __hash__(self) -> int:
        return 1


def loose(x: Loose | int, y: str | float) -> bool:
    return x == y


print(loose(Loose.ONE, "a"), loose(1, 1.0), loose(1, "a"))
