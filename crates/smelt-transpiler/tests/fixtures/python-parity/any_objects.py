"""What an `Any` slot holds beyond scalars: collections, exceptions, enums."""

from collections import Counter, OrderedDict, defaultdict, deque
from collections.abc import Iterator
from enum import Enum
from typing import Any


class Color(Enum):
    RED = 1
    BLUE = 2


class Oops(Exception):
    pass


def numbers() -> Iterator[int]:
    yield 1
    yield 2


def pick(n: int) -> int | str:
    return n if n > 0 else "neg"


def collections() -> None:
    queue: deque[int] = deque([1, 2], maxlen=3)
    held: Any = queue
    queue.append(3)
    print(held, held == queue, held == [1, 2, 3], bool(held))
    back: deque[int] = held
    back.append(4)
    print(queue)
    counts: Counter[str] = Counter("aab")
    tally: Any = counts
    counts["b"] += 5
    print(tally, tally == {"a": 2, "b": 6})
    groups: defaultdict[str, list[int]] = defaultdict(list)
    grouped: Any = groups
    groups["x"].append(1)
    print(grouped, type(grouped).__name__)
    ordered: OrderedDict[str, int] = OrderedDict()
    order: Any = ordered
    print(order, bool(order))
    ordered["k"] = 1
    print(order)


def exceptions() -> None:
    try:
        raise ValueError("bad", 3)
    except ValueError as error:
        kept: Any = error
        print(kept, repr(kept), type(kept).__name__, kept is error)
    try:
        raise Oops("own")
    except Oops as error:
        own: Any = error
        print(own, type(own).__name__)


def displays(flag: bool) -> None:
    empty: Any = []
    table: Any = {}
    mixed: Any = {1: "a", "b": [2.0, None]}
    made: Any = list()
    print(empty, table, mixed, made, {"n": empty})
    row: list[Any] = [1, [2], (3, "x")]
    print(row, [flag, row[0]] == [True, 1], (row[0], 2) == (1, 2))
    value: Any = 5
    chosen = value if flag else "none"
    print(chosen, value or 7, value and "last", None or value)


def others() -> None:
    color: Any = Color.RED
    print(color, color == Color.RED, color == Color.BLUE, color is Color.RED)
    red: Color = color
    print(red.name)
    source: Any = numbers()
    items: Iterator[int] = source
    print(next(items), next(items), type(source).__name__)
    first: Any = pick(1)
    second: Any = pick(-1)
    either: int | str = first
    print(first, second, either, type(first).__name__)


def main() -> None:
    collections()
    exceptions()
    displays(True)
    others()


main()
