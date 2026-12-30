"""Lists given through callables, optionals and `Any`; numbers in a `list[float]`."""

from collections.abc import Callable
from enum import IntEnum, StrEnum
from typing import Any


class Color(StrEnum):
    RED = "red"


class Level(IntEnum):
    LOW = 1


def kind(value: object) -> str:
    return type(value).__name__


def shout(names: list[str]) -> None:
    names.append(Color.RED)
    print(names)


def apply(act: Callable[[list[str]], None], names: list[str]) -> None:
    act(names)


table: dict[str, Callable[[list[str]], None]] = {"shout": shout}
held = ["a"]
apply(shout, held)
table["shout"](held)
print(held, len(held))
acts = [shout]
acts[0](held)
print(len(held))
numbers: list[float] = [1, 2.5]
numbers.append(3)
print(numbers, sum(numbers), sorted(numbers), max(numbers))
total = 0.0
for number in numbers:
    total += number * 2
print(total, numbers[0] / 2)
anything: Any = held
print(anything, kind(held))
back: list[str] = anything
back.append(Color.RED)
print(held[-1:], len(held) == len(back))
levels: list[int] = [Level.LOW, 2]
print(levels, levels[0] + 1)
scores: dict[str, float] = {"a": 1}
scores[Color.RED] = 2.5
print(scores)

pairs = [(Color.RED, 1), ("b", 2)]
print(pairs)
opt: list[str] | None = held if held else None
if opt is not None:
    opt.append(Color.RED)
    print(opt[-1:], len(held))
