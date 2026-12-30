"""Lists read out of `Any`, `*args`, class variables, `__iter__` and nested dictionaries."""

from enum import IntEnum, StrEnum
from typing import Any


class Color(StrEnum):
    RED = "red"
    BLUE = "blue"


def lend(names: Any) -> Any:
    return names


def tag(groups: list[list[str]], more: list[str]) -> list[list[str]]:
    joined = groups + [more]
    joined[0].append(Color.BLUE)
    joined.extend([[Color.RED]])
    return joined


class Store:
    names: list[str] = []

    def __init__(self) -> None:
        self.rows: list[tuple[str, list[str]]] = []

    def row(self, key: str, *cells: str, **extra: str) -> None:
        self.rows.append((key, list(cells)))
        self.names.append(key)
        print(cells, extra)

    def __iter__(self):
        return iter(self.rows)


first = ["a"]
more = ["b"]
start: list[list[str]] = [first]
joined = tag(start, more)
more.append(Color.RED)
print(joined, first, more)
got: list[str] = lend(first)
got.append("end")
print(first)
store = Store()
store.row(Color.RED, "x", Color.BLUE, k=Color.RED)
store.row("n")
for key, cells in store:
    cells.append(Color.RED)
    print(repr(key), cells)
print(store.rows, Store.names)
matrix: dict[str, dict[str, list[str]]] = {"a": {"b": [Color.RED]}}
matrix["a"]["b"] += ["c"]
matrix["a"].setdefault("d", []).append(Color.BLUE)
print(matrix, matrix["a"]["b"][0].upper())
seen: set[str] = set()
seen.add(Color.RED)
seen |= {"red", "z"}
print(len(seen), sorted(seen), Color.RED in seen, "red" in seen)
index: dict[str, int] = {Color.RED: 1}
index["red"] = 2
print(index, index[Color.RED], index.get("red"), list(index), list(index.items()))
head, *tail = [Color.RED, "p", Color.BLUE]
print(repr(head), tail)
print(", ".join(f"{c!r}" for c in first), sum(1 for c in first if isinstance(c, Color)))
