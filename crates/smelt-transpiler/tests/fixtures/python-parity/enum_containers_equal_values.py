"""Containers of enum members equal those of the texts and numbers they are."""

from enum import IntEnum, StrEnum


class Level(IntEnum):
    LOW = 1
    HIGH = 5


class Tone(StrEnum):
    SOFT = "soft"
    LOUD = "loud"


def main() -> None:
    print(
        {"soft"} == {Tone.SOFT},
        {Tone.SOFT} == {"soft"},
        {Level.LOW} == {1},
        {1} == {Level.LOW},
        {1.0} == {Level.LOW},
    )
    print(
        ["soft"] == [Tone.SOFT],
        [Tone.SOFT] == ["soft"],
        [Level.LOW] == [1],
        (1, 2) == (Level.LOW, 2),
    )
    print(
        {"soft": 1} == {Tone.SOFT: 1},
        {Tone.SOFT: 1} == {"soft": 1},
        {Level.LOW: 1} == {1: 1},
        {1: Level.LOW} == {1: 1},
    )
    print(
        {"soft"} != {Tone.LOUD},
        {"soft"} <= {Tone.SOFT},
        {Tone.SOFT} >= {"soft"},
        {"loud"} < {Tone.SOFT, Tone.LOUD},
    )
    print(
        {"soft"}.isdisjoint({Tone.SOFT}),
        {"soft"} & {Tone.SOFT} == {"soft"},
        len({"soft"} - {Tone.SOFT}),
    )


main()
