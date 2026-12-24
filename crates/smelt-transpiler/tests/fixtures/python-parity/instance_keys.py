# Instances as dict keys and set members, alone and inside a tuple or a frozen
# set: each is found again as the object it is.
from enum import Enum


class Color(Enum):
    RED = 1
    BLUE = 2


class Suit(Enum):
    CLUBS = "c"
    HEARTS = "h"


class Side(Enum):
    LEFT = 1
    RIGHT = 2


class Tile:
    def __init__(self, number: int) -> None:
        self.number = number


def enum_keys() -> None:
    names: dict[Color, str] = {Color.RED: "r"}
    names[Color.RED] = "s"
    print(len(names), names[Color.RED], Color.BLUE in names, names.get(Color.BLUE))


def enums_in_tuples() -> None:
    moves: dict[tuple[Suit, int], str] = {(Suit.CLUBS, 1): "a"}
    moves[(Suit.CLUBS, 1)] = "b"
    print(len(moves), (Suit.CLUBS, 1) in moves, (Suit.HEARTS, 1) in moves)
    runs: set[tuple[Suit, ...]] = {(Suit.CLUBS,), (Suit.CLUBS,), (Suit.CLUBS, Suit.HEARTS)}
    print(len(runs), (Suit.CLUBS, Suit.HEARTS) in runs, (Suit.HEARTS,) in runs)


def enums_in_frozen_sets() -> None:
    sides = frozenset([Side.LEFT, Side.RIGHT, Side.LEFT])
    print(len(sides), Side.LEFT in sides, sides == {Side.RIGHT, Side.LEFT})
    plans: dict[frozenset[Side], int] = {sides: 1}
    plans[frozenset([Side.RIGHT, Side.LEFT])] = 2
    print(len(plans), plans[sides], frozenset([Side.LEFT]) in plans)


def objects() -> None:
    first = Tile(1)
    twin = Tile(1)
    placed: dict[Tile, str] = {first: "a", twin: "b"}
    placed[first] = "c"
    print(len(placed), placed.get(first), placed.get(twin), Tile(1) in placed)
    held = frozenset([first, twin, first])
    print(len(held), first in held, Tile(1) in held)


enum_keys()
enums_in_tuples()
enums_in_frozen_sets()
objects()
