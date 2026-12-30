from typing import NamedTuple


class Length:
    def __init__(self, size: int) -> None:
        self.size = size


class Metre(Length):
    def __eq__(self, other: object) -> bool:
        return isinstance(other, Length) and self.size == other.size


class Foot(Length):
    pass


class Tall(NamedTuple):
    height: Metre


class Wide(NamedTuple):
    width: Foot


def lists(one: list[Metre] | list[Foot], other: list[Metre] | list[Foot]) -> bool:
    return one == other


def gaps(one: list[Metre | None] | list[Foot | None], other: list[Metre | None] | list[Foot | None]) -> bool:
    return one == other


def tuples(one: Tall | Wide, other: Tall | Wide) -> bool:
    return one == other


def main() -> None:
    print(lists([Metre(1)], [Foot(1)]), lists([Metre(1)], [Foot(2)]), lists([Foot(1)], [Foot(1)]))
    print(gaps([Metre(1), None], [Foot(1), None]), gaps([Metre(2), None], [Metre(2), None]), gaps([Foot(1)], [Metre(1)]))
    print(tuples(Tall(Metre(1)), Tall(Metre(1))), tuples(Tall(Metre(1)), Wide(Foot(2))))


main()
