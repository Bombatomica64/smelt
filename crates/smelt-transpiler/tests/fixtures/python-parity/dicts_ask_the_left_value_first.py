"""`==` of two dictionaries asks the value of the one on the left."""

from collections import OrderedDict, defaultdict


class Left:
    def __eq__(self, other: object) -> bool:
        print("left")
        return False


class Right:
    def __eq__(self, other: object) -> bool:
        print("right")
        return True


def same(one: dict[str, Left | Right], two: dict[str, Left | Right]) -> bool:
    return one == two


def by_number(one: dict[int, Left | Right], two: dict[int, Left | Right]) -> bool:
    return one == two


def ordered(
    one: OrderedDict[str, Left | Right], two: OrderedDict[str, Left | Right]
) -> bool:
    return one == two


def grouped(
    one: defaultdict[str, Left | Right], two: defaultdict[str, Left | Right]
) -> bool:
    return one == two


def listed(one: list[Left | Right], two: list[Left | Right]) -> bool:
    return one == two


def joined(one: tuple[Left | Right, int], two: tuple[Left | Right, int]) -> bool:
    return one == two


print(same({"k": Left()}, {"k": Right()}), same({"k": Right()}, {"k": Left()}))
print(by_number({1: Left()}, {1: Right()}), by_number({1: Right()}, {1: Left()}))
print(
    ordered(OrderedDict({"k": Left()}), OrderedDict({"k": Right()})),
    ordered(OrderedDict({"k": Right()}), OrderedDict({"k": Left()})),
)
print(grouped(defaultdict(Left, {"k": Left()}), defaultdict(Left, {"k": Right()})))
print(listed([Left()], [Right()]), listed([Right()], [Left()]))
print(joined((Left(), 1), (Right(), 1)), joined((Right(), 1), (Left(), 1)))
