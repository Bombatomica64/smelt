from typing import Any

from dataclasses import dataclass


@dataclass
class Point:
    x: int


numbers = [1, 2, 1, 3, 1]
print(
    numbers.index(1),
    numbers.index(1, 1),
    numbers.index(1, 3),
    numbers.index(1, -1),
    numbers.index(2, 0, 2),
)
print((1, 2, 1).index(1, 1), tuple(numbers).index(1, 1, 3), tuple(numbers).index(3, -2))
for start, stop in ((1, 2), (5, 9), (3, 1), (-9, 0), (2**70, 2**80)):
    try:
        print(numbers.index(1, start, stop))
    except ValueError as error:
        print(error)
try:
    print(tuple(numbers).index(2, 2))
except ValueError as error:
    print(error)
words = ["a", "b", "a"]
at = -1
found: list[int] = []
while True:
    try:
        at = words.index("a", at + 1)
    except ValueError:
        break
    found.append(at)
print(found)
nan = float("nan")
print([1.0, nan, 2.0, nan].index(nan, 2), [1.0, 2.0, 1.0].index(1, 1))
points = [Point(1), Point(2), Point(1)]
print(points.index(Point(1), 1))
mixed: list[int | str] = [1, "a", 1]
print(mixed.index(1, 1), mixed.index("a", -2))


def loose(items: list[Any], item: Any, start: Any) -> int:
    return items.index(item, start)


print(loose([1, 2, 1], 1, 1), loose(["x"], "x", 0))
try:
    print(loose([1], 1, "0"))
except TypeError as error:
    print(error)
loose_numbers: list[int | float] = [1, 2, 1]
print(loose_numbers.index(1.0, 1))
