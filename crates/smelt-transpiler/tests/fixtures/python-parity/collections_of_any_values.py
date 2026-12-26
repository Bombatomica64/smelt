"""Abstract collections written without what they hold: any values."""

from collections.abc import Collection, Iterable, Mapping, Sequence


def no_call(items: Sequence, table: Mapping, rest: Iterable) -> int:
    total = len(items) + len(table)
    for item in rest:
        if item == 1:
            total += 1
    return total


class Holder:
    def __init__(self, items: Sequence) -> None:
        self.items = items

    def first(self) -> object:
        return self.items[0]


def same(items: Sequence) -> Sequence:
    return items


def count(items: Collection) -> int:
    return len(items)


mixed: list[object] = ["a", 2]
print(Holder(mixed).first(), Holder(["b"]).first(), len(Holder([1, 2]).items))
print(same([1, 2]), same((1, 2)), count({1, 2, 3}), count("four"), count({1: 2}))
