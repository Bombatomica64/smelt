"""A number or a text finds the member of an enum that it equals."""

from enum import Enum, IntEnum, StrEnum
from typing import Any


class Level(IntEnum):
    LOW = 1
    HIGH = 5


class Tone(StrEnum):
    SOFT = "soft"
    LOUD = "loud"


class Kind(str, Enum):
    PLAIN = "plain"


def names() -> dict[Level, str]:
    return {Level.LOW: "low", Level.HIGH: "high"}


def by_number(key: Any) -> None:
    levels = names()
    print(key in levels, levels.get(key), levels.get(key, "none"))
    try:
        print(levels[key])
    except KeyError as error:
        print("KeyError", error)
    print(levels.pop(key, "gone"), levels)
    try:
        levels.pop(key)
    except KeyError as error:
        print("KeyError", error)
    others = names()
    try:
        del others[key]
        print(others)
    except KeyError as error:
        print("KeyError", error)


def from_sets() -> None:
    levels = {Level.LOW, Level.HIGH}
    print(1 in levels, 3 in levels, 5.0 in levels, True in levels, 1 not in levels)
    levels.discard(1)
    levels.discard(4)
    print(levels)
    levels.remove(5)
    print(levels)
    try:
        levels.remove(5)
    except KeyError as error:
        print("KeyError", error)


def by_text() -> None:
    tones = {Tone.SOFT: 1}
    print("soft" in tones, "loud" in tones, tones.get("soft"), tones.get("loud", 0))
    print("soft" in {Tone.SOFT}, "plain" in {Kind.PLAIN}, 1 in tones)
    pairs = {(Level.LOW, "a"): 1}
    pair: Any = (1, "a")
    print(pair in pairs, pairs[pair], (2, "a") in pairs)


def set_operators() -> None:
    levels = {Level.LOW, Level.HIGH}
    print(
        sorted(levels & {1, 2}),
        sorted(levels - {1}),
        sorted({1, 2} & levels),
        sorted({1, 2} - levels),
    )
    print(
        levels == {1, 5},
        levels <= {1, 5, 7},
        {1} < levels,
        levels.isdisjoint({1}),
        levels.isdisjoint([2]),
    )
    print(levels.issubset([1, 5]), levels.issuperset([1]), {"soft"} == {Tone.SOFT})
    print(
        sorted(levels.difference([1])),
        len({1, 2} ^ levels),
        len({"soft"} | {Tone.SOFT, Tone.LOUD}),
    )


def main() -> None:
    for key in (1, 2, 5.0, True, Level.HIGH, "low"):
        by_number(key)
    from_sets()
    by_text()
    set_operators()


main()
