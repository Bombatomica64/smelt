"""`==` of containers whose items are numbers of different types."""

from enum import IntEnum


class Level(IntEnum):
    LOW = 1
    HIGH = 5


print([1, 2] == [1.0, 2.0], (1, 2) == (1.0, 2), [True] == [1], (True, 2) == (1, 2))
print({1: 2} == {1.0: 2.0}, {1: 2} == {1.0: 3.0}, {1: 2} == {2.0: 2.0}, {1: 2} != {1.0: 2.0})
print([(1, 2)] == [(1.0, 2)], {1, 2} == {1.0, 2.0}, {1, 2} == {1.0, 3.0}, {True: "a"} == {1: "a"})
print([2**53 + 1] == [float(2**53)], (2**53 + 1,) == (float(2**53),))
print((Level.LOW, 2) == (1, 2), [Level.LOW] == [1], {Level.LOW: "a"} == {1: "a"}, [Level.HIGH] == [1.0])
names: list[int | None] = [1, None]
floats: list[float] = [1.0, 2.0]
others: list[float | None] = [1.0, None]
print(names == floats, names == others, floats == names, names != others)
mixed: list[int | str] = [1, "a"]
wide: list[float | str] = [1.0, "a"]
print(mixed == wide, mixed == [1, 2], [1, 2] == mixed, [1] == mixed)
nested: dict[str, list[int]] = {"a": [1, 2]}
print(nested == {"a": [1.0, 2.0]}, nested == {"a": [1.0]}, nested == {"b": [1.0, 2.0]})
empty: list[str] = []
none: list[int] = []
print(empty == none, ["a"] == [1], (1, "a") == ("a", 1), ((1, 2), 3) == ((1.0, 2.0), 3.0))
maybe: list[int] | None = None
some: list[int] | None = [1]


def same(left: list[int] | None, right: list[float]) -> bool:
    return left == right


print(same(maybe, [1.0]), same(some, [1.0]), same([], []))
print(empty == [1], [2] == empty, none == ["b"], {"a": empty} == {"a": [1]}, {"a": empty} == {"a": none})
