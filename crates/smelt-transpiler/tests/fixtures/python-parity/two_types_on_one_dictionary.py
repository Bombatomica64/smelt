"""A dictionary, and a set, that two names of different types share."""

from collections.abc import Callable
from typing import Any


class Shelf:
    def __init__(self) -> None:
        self.counts: dict[str, int] = {"a": 1}
        self.tags: set[str] = {"x"}


def read(run: Callable[[], object]) -> object:
    try:
        return run()
    except TypeError:
        return "TypeError"


def fill(target: dict[str, Any]) -> None:
    target["free"] = [1]


def bump(counts: dict[str, int]) -> None:
    for key in ("a", "b"):
        counts[key] = counts.get(key, 0) + 1
    counts["a"] += 10


def narrowed() -> None:
    wide: dict[str, Any] = {"a": 1}
    slot: Any = wide
    numbers: dict[str, int] = slot
    numbers["n"] = 2
    wide["m"] = 3
    print(wide, numbers, numbers["m"] + 1)
    wide["m"] = "text"
    print(read(lambda: numbers["m"] + 1), numbers["n"] + 1)


def main() -> None:
    shelf = Shelf()
    slot: Any = shelf.counts
    wide: dict[str, Any] = slot
    bump(shelf.counts)
    print(shelf.counts, wide, slot, wide is slot)
    fill(wide)
    bump(shelf.counts)
    print(shelf.counts, len(shelf.counts), "free" in shelf.counts, "no" in shelf.counts)
    print(read(lambda: shelf.counts["free"] + 1), shelf.counts["a"] + 1)
    del shelf.counts["free"]
    print(wide, [key for key in shelf.counts], sum(shelf.counts.values()))
    for key, value in wide.items():
        shelf.counts[key] = 5
        print(key, value)
    print(sorted(shelf.counts.items()), wide.get("a"), wide.pop("a"), shelf.counts)
    shelf.counts.clear()
    print(wide, slot == {}, not wide)
    tags: Any = shelf.tags
    loose: set[Any] = tags
    loose.add(3)
    shelf.tags.add("y")
    print(len(shelf.tags), 3 in loose, "y" in loose, "y" in shelf.tags)
    loose.discard(3)
    shelf.tags.discard("x")
    print(shelf.tags, loose, shelf.tags == loose)
    loose.clear()
    print(shelf.tags, len(shelf.tags))
    ints: dict[int, list[int]] = {1: [1]}
    held: Any = ints
    floats: dict[int, list[Any]] = held
    floats[1].append("in")
    floats[2] = [2]
    ints[2].append(3)
    print(ints, floats, held)
    ints.setdefault(4, []).append(4)
    print(floats.get(4), floats[4] is ints[4])
    copied = ints.copy()
    copied[9] = []
    print(len(ints), len(copied))
    narrowed()


main()
