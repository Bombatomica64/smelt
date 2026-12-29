from enum import Enum


class Color(Enum):
    RED = 1
    BLUE = 2

    def is_red(self) -> bool:
        return self == Color.RED

    def is_not(self, other: "Color") -> bool:
        return self != other and not self == other


class Money:
    def __init__(self, cents: int) -> None:
        self.cents = cents

    def __eq__(self, other: object) -> bool:
        return isinstance(other, Money) and self.cents == other.cents

    def __hash__(self) -> int:
        return hash(self.cents)

    def __lt__(self, other: "Money") -> bool:
        return self.cents < other.cents

    def same(self, other: "Money") -> bool:
        return self == other and other == self and not self != other

    def less(self, other: "Money") -> bool:
        return self < other


def grown(names: list[str], copy: list[str]) -> list[bool]:
    before = names == copy
    names.append("x")
    first = names == copy
    copy.append("x")
    return [before, first, copy == names, names != copy, names < copy, names in [copy]]


def merged(ages: dict[str, int], other: dict[str, int], seen: set[int]) -> list[bool]:
    ages["a"] = 1
    seen.add(3)
    return [ages == other, other == ages, ages != other, seen == {3}, {3} == seen]


print(Color.RED.is_red(), Color.BLUE.is_red(), Color.RED.is_not(Color.BLUE))
print(Money(1).same(Money(1)), Money(1).less(Money(2)), Money(1).same(Money(3)))
print(grown(["a"], ["a"]), grown([], ["b"]))
print(merged({}, {"a": 1}, set()))
