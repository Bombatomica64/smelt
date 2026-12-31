from enum import Enum
from typing import Literal

Mode = Literal["fast", "slow"]


class Color(Enum):
    RED = 0
    BLUE = 1


def modes(xs: list[Mode | int]) -> None:
    held = set(xs)
    print(len(held), 0 in held, 1 in held, "slow" in held)
    counted: dict[Mode | int, int] = {}
    for x in xs:
        counted[x] = counted.get(x, 0) + 1
    print(counted)


def colors(xs: list[Color | int]) -> None:
    held = set(xs)
    print(len(held), 0 in held, 1 in held, Color.BLUE in held)


def only_modes(xs: list[Mode]) -> None:
    held = {x for x in xs}
    print(held == {"fast", "slow"}, held == {"slow"}, len(held), "slow" in held)
    counted: dict[Mode, int] = {}
    for x in xs:
        counted[x] = counted.get(x, 0) + 1
    print(counted, {x: 1 for x in xs} == {"fast": 1, "slow": 1})


def compared(one: Mode | int, other: str | float) -> None:
    print(one == other, other == one, one != other, one in [other], [one] == [other])


def paired(xs: list[tuple[Mode, int]], one: Mode | None) -> None:
    held = set(xs)
    print(len(held), ("fast", 0) in held, ("slow", 0) in held, one in {None, "fast"})


modes(["fast", 0, 0])
modes([0, "slow", "fast"])
colors([Color.RED, 0, 0])
only_modes(["slow", "fast", "slow"])
only_modes(["slow"])
compared("fast", "fast")
compared("fast", 0.0)
compared(0, 0.0)
compared(1, "slow")
paired([("fast", 0), ("slow", 1), ("fast", 0)], None)
paired([("slow", 0)], "slow")
