"""Unions of string literals inside other types: lists, dicts, sets, tuples, callables, generics and methods."""

import asyncio
import json
from abc import ABC, abstractmethod
from collections.abc import Iterator
from dataclasses import dataclass, field
from typing import Any, Callable, Generic, Literal, Optional, TypeVar

Mode = Literal["fast", "slow"]
Key = Literal["a", "b", "c"]
T = TypeVar("T")


@dataclass
class Options:
    modes: list[Mode]
    by: dict[str, Mode] = field(default_factory=dict)
    pair: tuple[Mode, Key] = ("slow", "c")
    picks: set[Key] = field(default_factory=set)


@dataclass
class Told:
    modes: list[Mode]


class Shape(ABC):
    @abstractmethod
    def kind(self, key: Key) -> Mode: ...

    def both(self, key: Key) -> list[Mode]:
        return [self.kind(key), flip(self.kind(key))]


class Square(Shape):
    def kind(self, key: Key) -> Mode:
        return "fast" if key == "a" else "slow"


class Stack(Generic[T]):
    def __init__(self) -> None:
        self.items: list[T] = []

    def push(self, item: T) -> None:
        self.items.append(item)

    def last(self) -> Optional[T]:
        return self.items[-1] if self.items else None


def flip(mode: Mode) -> Mode:
    return "slow" if mode == "fast" else "fast"


def each(modes: list[Mode], turn: Callable[[Mode], Mode]) -> list[Mode]:
    return [turn(mode) for mode in modes]


def turns() -> Iterator[Mode]:
    yield "fast"
    yield "slow"


def parse(word: str) -> Optional[Mode]:
    return word if word == "fast" or word == "slow" else None


def at(modes: list[Mode], places: list[int]) -> Mode:
    for place in places:
        found = modes[place]
    return found


def two(modes: list[Mode]) -> str:
    first, second = modes
    return first + "-" + second


def compared(options: Options, words: list[str], others: list[Literal["slow", "none"]]) -> None:
    """Containers of the union, beside those of texts and of another union."""
    print(options.modes == words, words == options.modes, options.modes != ["slow"], options.modes == others)
    print(options.pair == ("slow", "c"), options.pair < ("slow", "d"), max([("slow", "a"), options.pair]))
    print(options.by == {"x": "slow"}, options.picks == {"a"}, {mode for mode in options.modes} == {other for other in others})


def spill(told: Told, value: Any) -> None:
    told.modes.append(value)


async def later(mode: Mode) -> Mode:
    await asyncio.sleep(0)
    return flip(mode)


async def run() -> None:
    print(await later("fast"), await asyncio.gather(later("fast"), later("slow")))
    task = asyncio.create_task(later("slow"))
    print(await task == "fast", await asyncio.wait_for(later("fast"), 5))


def main() -> None:
    options = Options(["fast"], {"x": "slow"}, picks={"a"})
    options.modes.append("slow")
    options.modes.extend(["fast", "slow"])
    options.modes.insert(0, "slow")
    print(options, options.modes[0], options.modes[-1], options.modes[1:3], options.modes.count("slow"))
    print(sorted(options.modes), max(options.modes), options.modes.index("fast"), "fast" in options.modes)
    options.modes.sort(reverse=True)
    print(options.modes, "-".join(options.modes), options.modes.pop(), list(reversed(options.modes)), options.modes * 2)
    print(each(options.modes, flip), each(options.modes, lambda mode: mode), [len(mode) for mode in options.modes])
    first, key = options.pair
    print(first, key, options.pair, first == "slow", options.picks, "b" in options.picks)
    print(options.by, options.by["x"], options.by.get("y"), options.by.get("y", "fast"), list(options.by.values()))
    counts: dict[Mode, int] = {}
    for mode in options.modes:
        counts[mode] = counts.get(mode, 0) + 1
    print(counts, sorted(counts), sorted(counts.items(), key=lambda item: item[1]), {mode for mode in options.modes} == {"fast", "slow"})
    shapes: list[Shape] = [Square()]
    print([shape.both("a") for shape in shapes], shapes[0].kind("b"))
    stack: Stack[Mode] = Stack()
    print(stack.last())
    stack.push("fast")
    words: Stack[str] = Stack()
    words.push("any")
    print(stack.last() == "fast", stack.items, words.last())
    print(list(turns()), [parse(word) for word in ("fast", "no")], [mode for mode in turns() if mode != "fast"])
    options.modes[1:1] = ["slow"]
    print(at(options.modes, [0, -1]), two(["slow", "fast"]), max(options.modes, key=len))
    try:
        print(at(options.modes, []))
    except UnboundLocalError as error:
        print("unbound", error)
    compared(Options(["slow"], {"x": "slow"}, picks={"a"}), ["slow"] * 1, ["slow"])
    compared(options, ["slow", "none"], ["none"])
    print(json.dumps(options.modes), json.dumps({"by": options.by, "none": None}), json.dumps([options.pair]))
    told = Told(["fast"])
    spill(told, "wrong")
    print(told, told.modes[1])
    nested: list[list[Mode]] = [["fast"], []]
    nested[1].append("slow")
    print(nested, [mode for row in nested for mode in row], list(zip(options.modes, nested)), list(enumerate(nested[0])))


main()
asyncio.run(run())
