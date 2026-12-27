"""A loop over a list that is given an item of another type before, or while, it runs."""

from collections.abc import Callable
from typing import Any


def spill(target: Any, value: Any) -> None:
    target.append(value)


def total(xs: list[int]) -> int:
    acc = 0
    for x in xs:
        acc += x * 2
        print("item", x)
    return acc


def grown(xs: list[int]) -> list[int]:
    seen: list[int] = []
    for x in xs:
        if x > 3:
            continue
        if x == 0:
            break
        xs.append(x + 2)
        seen.append(x)
    return seen


def spilled_while_walked(xs: list[int]) -> int:
    acc = 0
    for x in xs:
        acc += x
        if x == 2:
            spill(xs, "late")
        print("walked", acc)
    return acc


def pairs(xs: list[int], ys: list[int]) -> list[int]:
    out: list[int] = []
    for x in xs:
        for y in ys:
            out.append(x * y)
    return out


def callbacks(xs: list[int]) -> list[int]:
    adders: list[Callable[[int], int]] = []
    for x in xs:

        def add(n: int, base: int = x) -> int:
            return n + base

        adders.append(add)
    return [add(10) for add in adders]


def main() -> None:
    xs = [1, 2, 3]
    print(total(xs), grown([1, 2]), pairs(xs, [4, 5]), callbacks(xs))
    spill(xs, "four")
    try:
        print(total(xs))
    except TypeError:
        print("not a number")
    print(xs)
    ys = [1, 2, 3]
    try:
        print(spilled_while_walked(ys))
    except TypeError:
        print("not a number")
    print(ys)
    ys.pop()
    print(total(ys), pairs(ys, ys))


main()
