"""Functions that change a dict or a list they are called with."""

from collections.abc import Callable


def changed_dict() -> str:
    d = {"a": 1, "b": 2}

    def step(given: dict[str, int]) -> int:
        return d.pop("a") + len(given)

    return f"{step(d)},{len(d)}"


def changed_list() -> str:
    xs = [1, 2, 3]

    def step(x: int, given: list[int]) -> int:
        return xs.pop() + x + len(given)

    return f"{step(xs[0], xs)},{len(xs)}"


def handed_on() -> str:
    d = {"a": 1}

    def step(key: str) -> int:
        return d.pop(key)

    def apply(value: str, f: Callable[[str], int]) -> int:
        return f(value)

    return f"{apply('a', step)},{len(d)}"


print(changed_dict(), changed_list(), handed_on())
