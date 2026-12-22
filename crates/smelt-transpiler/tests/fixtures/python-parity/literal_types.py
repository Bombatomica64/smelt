"""`Literal[...]` types: declared, aliased, inferred and mixed."""

from enum import Enum
from typing import Literal

Mode = Literal["r", "w"]


class Color(Enum):
    RED = 1
    BLUE = 2


def pick(n: int) -> int | str:
    return n if n > 0 else "neg"


def ratio(n: int) -> float | str:
    return 0.5 if n > 0 else "none"


def opened(name: str, mode: Mode = "r") -> str:
    return f"{name}:{mode}"


def level(code: Literal[-1, 0, 1]) -> int:
    return code * 10


def mixed(first: bool) -> Literal[1, "one"]:
    return 1 if first else "one"


def maybe(found: bool) -> Literal["yes", None]:
    return "yes" if found else None


def warm(color: Literal[Color.RED]) -> str:
    return color.name


def comma() -> Literal["a, b", "c"]:
    return "a, b"


def main() -> None:
    for n in (1, -1):
        value = pick(n)
        if isinstance(value, int):
            print(value + 1)
        else:
            print(value.upper())
        print(ratio(n))
    print(opened("log"), opened("log", "w"))
    print(level(-1), level(1), mixed(True), mixed(False))
    print(maybe(True), maybe(False), warm(Color.RED), comma().split(", "))


main()
