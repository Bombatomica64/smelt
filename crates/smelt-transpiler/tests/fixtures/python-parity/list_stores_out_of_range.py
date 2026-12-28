# A store to an item a list does not have raises, however the list is reached.
from typing import Any

log: list[str] = []


def noted(name: str, value: int) -> int:
    log.append(name)
    return value


class Box:
    def __init__(self) -> None:
        self.items = [1, 2]


def put[T](items: list[T], index: int, value: T) -> str:
    try:
        items[index] = value
    except IndexError as error:
        return str(error)
    return "stored"


def sieve(limit: int) -> list[int]:
    marks = [True] * limit
    for number in range(2, limit):
        if marks[number]:
            for multiple in range(number * number, limit, number):
                marks[multiple] = False
    return [number for number in range(2, limit) if marks[number]]


def grow(items: list[int]) -> int:
    items.append(7)
    return 8


def attempt(name: str, index: int) -> None:
    items = [1, 2]
    try:
        items[index] = 9
    except IndexError as error:
        print(name, repr(error))
    print(name, items)


attempt("set past", 7)
attempt("set at length", 2)
attempt("set below", -3)
attempt("set negative", -1)
items = [1, 2]
try:
    items[5] += 1
except IndexError as error:
    print("add", repr(error), items)
try:
    items[2], other = 5, 6
except IndexError as error:
    print("unpack", repr(error), items)
try:
    for items[3] in [1, 2]:
        print("no")
except IndexError as error:
    print("for", repr(error), items)
box = Box()
try:
    box.items[4] = 1
except IndexError as error:
    print("field", repr(error), box.items)
held = {"a": [1]}
try:
    held["a"][1] = 2
except IndexError as error:
    print("dict", repr(error), held)


def outer() -> list[int]:
    inside = [1]

    def change() -> None:
        inside[3] = 2

    try:
        change()
    except IndexError as error:
        print("closure", repr(error))
    return inside


print(outer())
wide: list[Any] = [1, "a"]
try:
    wide[2] = "b"
except IndexError as error:
    print("any", repr(error), wide)
anything: Any = [1]
try:
    anything[1] = 2
except IndexError as error:
    print("Any", repr(error), anything)
grid = [[0, 0], [0, 0]]
try:
    grid[1][2] = 1
except IndexError as error:
    print("grid", repr(error), grid)
try:
    grid[2] = [1]
except IndexError as error:
    print("row", repr(error), grid)
for index in [7, -3]:
    try:
        del items[index]
    except IndexError as error:
        print("del", repr(error), items)
    try:
        items.pop(index)
    except IndexError as error:
        print("pop", repr(error), items)
empty: list[int] = []
try:
    empty.pop()
except IndexError as error:
    print("pop", repr(error))
names = ["a"]
try:
    names[1] = "b"
except IndexError as error:
    print("str", repr(error), names)
del items[-1]
items[0] = 4
print(items, items.pop(0), items)
row = [1, 2, 3]
try:
    row[noted("index", 5)] = noted("value", 1)
except IndexError as error:
    print(error, log, row)
row[0], row[-1] = row[-1], row[0]
row[1] = row[0] + row[2]
row[-1] += noted("more", 4)
print(row, log)
row[3] = grow(row)
print(row)
print(put(row, 9, 1), put(row, -4, 0), put(["a"], 1, "b"), put(["a"], 0, "b"), row)
print(sieve(30))
shared: Any = row
shared.append("q")
row[4] = 5
try:
    row[5] = 6
except IndexError as error:
    print(error, shared)
try:
    row[2**70] = 1
except IndexError as error:
    print(error)
rows = [[0] * 2 for _ in range(2)]
rows[1][-2] = 3
rows[0] = [9]
print(rows)
matrix = {"m": rows}
matrix["m"][0][0] -= 1
print(matrix)
