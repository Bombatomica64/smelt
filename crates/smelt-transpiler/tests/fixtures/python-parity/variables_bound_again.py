"""A variable without an annotation given values of several types."""

import json
from typing import Any


def scalar(flag: bool) -> str:
    if flag:
        x = 1
        print(x + 1)
    else:
        x = "a"
        print(x.upper())
    return str(x)


def seq(flag: bool) -> str:
    x = 1
    print(x + 1)
    x = "a"
    print(x.upper())
    if flag:
        x = [2.5]
        x.append(1.5)
    return str(x)


def loop() -> None:
    x = 0
    for i in range(3):
        if isinstance(x, int):
            x = "s" + str(x)
        else:
            x = i
    print(x)


def total(rows: list[dict]) -> int:
    return sum(len(row) for row in rows)


def run(flag: bool) -> int:
    if flag:
        rows = [{"a": "x", "b": "y"}]
    else:
        rows = [json.loads(text) for text in ['{"a": 1}', "{}"]]
    return total(rows)


print(scalar(True), scalar(False), seq(True), seq(False))
loop()
print(run(True), run(False))


class Dog:
    def name(self) -> str:
        return "dog"


class Cat:
    def name(self) -> str:
        return "cat"


def animals(flag: bool) -> str:
    pet = Dog()
    first = pet.name()
    if flag:
        pet = Cat()
    return first + pet.name()


def halves(n: int) -> float:
    x = n
    while x > 1:
        x = x / 2
    return x


def absent(names: list[str]) -> str:
    found = None
    for name in names:
        if name.startswith("b"):
            found = name
            break
    if found is None:
        return "none"
    return found.upper()


def dropped(text: str) -> str:
    value = text
    if not text:
        value = None
    return "empty" if value is None else value + "!"


def items() -> None:
    xs = [3]
    print(xs)
    xs = [n * 2 for n in xs]
    xs = [1, 2]
    print(xs[0] + 1)


def inner() -> str:
    state = 0

    def step() -> None:
        nonlocal state
        state = "done"

    step()
    return str(state)


print(animals(True), animals(False), halves(8), halves(5))
print(absent(["a", "bc"]), absent([]), dropped(""), dropped("x"), inner())
items()
