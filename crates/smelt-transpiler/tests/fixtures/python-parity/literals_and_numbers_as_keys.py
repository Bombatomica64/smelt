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


modes(["fast", 0, 0])
modes([0, "slow", "fast"])
colors([Color.RED, 0, 0])
