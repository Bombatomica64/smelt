# An operand keeps the value it had before a later one runs a method that writes the
# variable. Each later operand here runs one in another way.
from collections.abc import Callable, Iterator
from typing import Any


def pair(first: object, second: object) -> str:
    return str(first) + "," + str(second)


class Box:
    def __init__(self, write: Callable[[], None]) -> None:
        self.write = write

    def __bool__(self) -> bool:
        self.write()
        return True

    def __len__(self) -> int:
        self.write()
        return 4

    def __contains__(self, item: int) -> bool:
        self.write()
        return True

    def __getitem__(self, item: int) -> int:
        self.write()
        return item

    def __add__(self, other: int) -> int:
        self.write()
        return other

    def __radd__(self, other: int) -> int:
        self.write()
        return other

    def __neg__(self) -> int:
        self.write()
        return 3

    def __abs__(self) -> int:
        self.write()
        return 3

    def __eq__(self, other: object) -> bool:
        self.write()
        return True

    def __lt__(self, other: object) -> bool:
        self.write()
        return True

    def __hash__(self) -> int:
        self.write()
        return 1

    def __str__(self) -> str:
        self.write()
        return "s"

    def __repr__(self) -> str:
        self.write()
        return "r"

    def __call__(self) -> int:
        self.write()
        return 1

    @property
    def size(self) -> int:
        self.write()
        return 3

    @size.setter
    def size(self, wanted: int) -> None:
        self.write()

    def __setitem__(self, key: int, value: int) -> None:
        self.write()


class Bag:
    def __init__(self, write: Callable[[], None]) -> None:
        self.write = write

    def __iter__(self) -> Iterator[int]:
        self.write()
        return iter([1, 2])


n = 0


def write() -> None:
    global n
    n = n + 1


def of_class(x: Box) -> None:
    print(pair(n, bool(x)), pair(n, len(x)), pair(n, 3 in x), pair(n, x[3]))
    print(pair(n, list(Bag(write))), pair(n, x + 3), pair(n, 3 + x), pair(n, -x), pair(n, abs(x)))
    print(pair(n, x == x), pair(n, x < x), pair(n, hash(x)), pair(n, x in [Box(write)]))
    print(pair(n, str(x)), pair(n, f"{x}"), pair(n, [x]), pair(n, x()), pair(n, x.size))
    print(pair(n, len(sorted([x, x]))), pair(n, max([x, x]) is x), pair(n, {x: 1}[x]))
    print(pair(n, not x), pair(n, 1 if x else 2), n)


def of_any(x: Any) -> None:
    print(pair(n, len(x)), pair(n, 3 in x), pair(n, x[0]), pair(n, x + 3), pair(n, x == x))
    print(pair(n, str(x)), pair(n, f"{x}"), pair(n, x.size), pair(n, {x: 1}[x]), n)


def of_union(x: Box | str) -> None:
    print(pair(n, bool(x)), pair(n, len(x)), pair(n, x == x), pair(n, str(x)), n)


def nonlocal_name() -> str:
    count = 1

    def add() -> None:
        nonlocal count
        count = count + 10

    x = Box(add)
    y: Box | None = x
    text = pair(count, bool(x)) + ";" + pair(count, x.size) + ";" + pair(count, x == x)
    text += ";" + pair(count, y or 2) + ";" + pair(count, f"{x}")
    before = count
    x.size = 5
    x[1] = 6
    return text + ";" + pair(before, count)


box = Box(write)
of_class(box)
of_any(box)
of_union(box)
print(nonlocal_name())
