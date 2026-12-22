"""Module functions held as values, and union items stored in containers."""

import asyncio
from collections.abc import Callable


def base(n: int) -> int:
    return n + 1


# Read at import, beside an import of `asyncio`.
start = base(2)
limit: int = base(start)


def positive(n: int) -> bool:
    return n > 0


def negative(n: int) -> bool:
    return n < 0


def double(n: int) -> int:
    return n * 2


def negate(n: int) -> int:
    return -n


def checked(n: int) -> int:
    if n < 0:
        raise ValueError(f"negative: {n}")
    return n


def pick(flag: bool) -> Callable[[int], bool] | None:
    if flag:
        return positive
    return None


def either(flag: bool) -> Callable[[int], bool]:
    return positive if flag else negative


def later(flag: bool) -> Callable[[int], int] | None:
    return (lambda n: n + 10) if flag else None


class Hooks:
    def __init__(self, step: Callable[[int], int] | None = None) -> None:
        self.step = step

    def run(self, n: int) -> int:
        step = self.step
        if step is None:
            return n
        return step(n)


def functions() -> None:
    chosen = pick(True)
    if chosen is not None:
        print(chosen(3), chosen(-3))
    if chosen:
        print(chosen(4))
    print(pick(False) is None, either(True)(3), either(False)(3))

    held: Callable[[int], bool] | None = positive
    if held is not None:
        print(held(1))
    typed: Callable[[int], bool] = negative
    print(typed(2))
    plain = double
    print(plain(5))

    steps = [double, negate]
    print([step(3) for step in steps])
    table = {"double": double, "negate": negate}
    print(table["negate"](4))
    print(table.get("negate", checked)(4), table.get("other", checked)(4))
    print(table.setdefault("checked", checked)(6), table.pop("gone", checked)(8), len(table))
    pair = (double, negate)
    print(pair[0](1), pair[1](1))
    print(Hooks(double).run(2), Hooks().run(2), Hooks(None).run(2))

    pending: list[Callable[[int], int]] = []
    pending.append(negate)
    pending.append(lambda n: n + 1)
    pending.insert(0, checked)
    print([step(1) for step in pending])
    try:
        print(pending[0](-1))
    except ValueError as error:
        print("caught", error)


def containers() -> None:
    numbers: list[float | int] = [1.5]
    numbers.append(3)
    numbers.insert(0, 4)
    more = [1, 2]
    numbers.extend(more)
    numbers.extend([5, 2.5])
    more.append(9)
    alias = numbers
    alias.append(3.0)
    print(numbers, len(numbers), more)

    mixed: list[int | str] = ["a"]
    mixed.append(3)
    mixed.append("b")
    print(mixed)

    gaps: list[int | None] = []
    gaps.append(3)
    gaps.append(None)
    gaps.extend(more)
    print(gaps)

    table: dict[str, int | str] = {}
    print(table.setdefault("a", 1), table.setdefault("b", "x"), table.setdefault("a", "y"), table)
    print(table.get("a", 0), table.get("c", 7), table.get("b", "none"))
    print(table.pop("a", "gone"), table.pop("a", "gone"), table)


async def total(n: int) -> int:
    await asyncio.sleep(0)
    return n + start + limit


async def main() -> None:
    functions()
    containers()
    print(await total(1))


asyncio.run(main())
