from collections.abc import Callable
from typing import Any


class Name:
    def __init__(self, text: str) -> None:
        self.text = text

    def __eq__(self, other: object) -> bool:
        return isinstance(other, Name) and other.text == self.text

    def __hash__(self) -> int:
        return hash(self.text)

    def __repr__(self) -> str:
        return f"Name({self.text})"


def fill(counts: dict[Any, int]) -> None:
    try:
        counts[2] = 1
        counts["a"] = 2
        counts[1.5] = 3
        counts[None] = 4
        counts[(1, "x")] = 5
        counts[Name("n")] = 6
        counts["a"] += 10
        counts[Name("n")] += 10
    except KeyError as error:
        print("no entry", error)
    print(len(counts), counts)


def fill_any(held: dict[Any, Any]) -> None:
    try:
        held[2] = "two"
        held["a"] = 2
        held[Name("n")] = Name("m")
        held["a"] += 1
    finally:
        print(len(held), held)


def fill_in_loop(counts: dict[Any, int]) -> None:
    try:
        for step in range(3):
            counts[step] = step
            counts["last"] = step
    except KeyError as error:
        print("no entry", error)
    print(counts)


def fill_narrowed(counts: dict[Any, int] | None) -> None:
    if counts is None:
        return
    try:
        counts["a"] = 1
        counts["a"] += 1
    except KeyError as error:
        print("no entry", error)
    print(counts)


def filler() -> Callable[[], int]:
    counts: dict[Any, int] = {}

    def run() -> int:
        try:
            counts["runs"] = len(counts) + 1
            counts[len(counts)] = 0
            counts.setdefault("runs", 9)
            counts.setdefault(None, 9)
            counts.pop(None)
        except KeyError as error:
            print("no entry", error)
        return len(counts)

    return run


def fill_pairs(counts: dict[tuple[str, Any], int]) -> None:
    try:
        counts["a", 1] = 1
        counts["a", "b"] = 2
        counts["n", Name("n")] = 3
        counts["a", 1] += 5
        print(counts["a", 1], counts["n", Name("n")])
    except KeyError as error:
        print("no entry", error)
    print(len(counts), counts)


def adder() -> Callable[[Any], int]:
    seen: set[Any] = set()

    def run(value: Any) -> int:
        try:
            seen.add(value)
            seen.add(Name("n"))
            seen.remove(Name("n"))
        except KeyError as error:
            print("no entry", error)
        return len(seen)

    return run


class Tally:
    def __init__(self) -> None:
        self.counts: dict[Any, int] = {}

    def add(self, key: str) -> None:
        try:
            self.counts[key] = 1
            self.counts[key] += 1
        except KeyError as error:
            print("no entry", error)


fill({})
fill_any({})
fill_in_loop({})
fill_narrowed({})
fill_pairs({})
run = filler()
print(run(), run())
add = adder()
print(add(1), add("a"), add(1))
tally = Tally()
tally.add("a")
tally.add("b")
print(tally.counts)
top: dict[Any, int] = {}
try:
    top[1] = 1
    top["one"] = 1
    top[1] += 1
except KeyError as error:
    print("no entry", error)
print(top)
