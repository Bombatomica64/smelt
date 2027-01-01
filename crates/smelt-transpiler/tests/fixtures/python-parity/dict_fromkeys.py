"""`dict.fromkeys`, and containers of `None` that are given values later."""

from collections import OrderedDict
from collections.abc import Iterable
from dataclasses import dataclass, field
from enum import Enum


class Color(Enum):
    RED = 1
    BLUE = 2


def unique[T](items: list[T]) -> list[T]:
    return list(dict.fromkeys(items))


def table[K, V](keys: list[K], value: V) -> dict[K, V]:
    return dict.fromkeys(keys, value)


class Later:
    def __init__(self, names: list[str]) -> None:
        self.last = {name: None for name in names}
        self.seen = dict.fromkeys(names)
        self.more = {"a": None}
        self.sums = dict.fromkeys(names, 0)
        self.hits = [None for name in names]

    def add(self, name: str, value: int) -> None:
        self.last[name] = value
        self.seen[name] = str(value)
        self.hits.append(value)


def say(name: str, value: int) -> int:
    print("arg", name)
    return value


def names() -> list[str]:
    print("names")
    return ["x", "y"]


@dataclass
class Board:
    cells: dict[tuple[int, int], str]
    seen: dict[str, None] = field(default_factory=dict)


class Table:
    def __init__(self, names: Iterable[str]) -> None:
        self.rows = dict.fromkeys(names, 0)
        self.last = dict.fromkeys(names)

    def add(self, name: str) -> None:
        self.rows[name] += 1
        self.last[name] = None


class Own:
    def fromkeys(self, keys: list[int], value: int) -> int:
        return len(keys) + value


def in_a_function() -> None:
    later = dict.fromkeys(["a", "b"])
    later["a"] = 5
    print(later)
    words = dict.fromkeys(names(), say("v", 3))
    words["z"] = 4
    print(words, sum(words.values()))
    board = Board(dict.fromkeys([(0, 0), (0, 1)], "."))
    board.cells[0, 1] = "#"
    board.seen |= dict.fromkeys(["q"])
    print(board)
    table = Table(["r", "s"])
    table.add("r")
    print(table.rows, table.last)
    print(Own().fromkeys([1, 2], 3))
    groups: dict[str, list[int]] = dict.fromkeys(["g", "h"], [])
    groups["g"].append(1)
    print(groups)
    print("x" in dict.fromkeys("xyz"), len(dict.fromkeys("xyzx")))
    print(dict.fromkeys("ab", 1) == {"a": 1, "b": 1})
    ordered = OrderedDict.fromkeys(["b", "a"], 0)
    ordered.move_to_end("b")
    ordered["c"] = 2
    print(ordered)
    print({**dict.fromkeys("ab", 0), "c": 1})
    print(dict.fromkeys(i % 3 for i in range(7)))
    for key, item in dict.fromkeys(["t", "u"], 1.5).items():
        print(key, item)
    mixed = dict.fromkeys(["a", 1], 0)
    print(mixed)
    print(dict[str, int].fromkeys(["w"], 1))
    print(list(dict.fromkeys([1, True, 1.0])))
    pairs = dict.fromkeys(zip("ab", [1, 2]), False)
    print(pairs)
    try:
        dict.fromkeys([[1]], 0)
    except TypeError as error:
        print(error)


def filled_later() -> None:
    keys = ["a", "b"]
    numbers = {key: None for key in keys}
    numbers["a"] = 5
    print(numbers)
    items = [None for _ in keys]
    items.append(5)
    print(items)
    later = Later(["a", "b"])
    later.add("b", 4)
    print(later.last, later.more, later.seen, later.sums, later.hits)
    seen = later.seen["b"]
    if seen is not None:
        print(seen.upper(), len(seen))


print(dict.fromkeys(["a", "b"], 1))
print(dict.fromkeys([1, 2]))
print(dict.fromkeys("hello"))
print(dict.fromkeys(range(3), "x"))
print(dict.fromkeys({"k": 1}, 2.5))
print(dict.fromkeys((Color.RED, Color.BLUE), 0))
print(dict.fromkeys(x * 2 for x in range(3)))
print(list(dict.fromkeys(["b", "a", "b"])))
shared = dict.fromkeys(["p", "q"], [0])
shared["p"].append(1)
print(shared)
counts: dict[str, int] = dict.fromkeys(["m", "n"], 0)
counts["m"] += 1
print(counts)
maybe: dict[str, int | None] = dict.fromkeys(["m", "n"])
maybe["m"] = 3
print(maybe)
print(dict.fromkeys([], 1))
print(OrderedDict.fromkeys(["z", "y"], 1))
print(unique([3, 1, 3]), unique(["b", "b"]))
print(table(["a"], 1), table([1, 2], "v"))
top = {key: None for key in ["a", "b"]}
top["a"] = 5
print(top)
in_a_function()
filled_later()
