"""A `TypedDict` made with a key that only running tells, in a program that has every type."""

from typing import TypedDict


class Cfg(TypedDict, total=False):
    host: str
    port: int


def joined(first: str, second: str) -> str:
    return first + second


def main() -> None:
    first: Cfg = {"port": 1}
    name = joined("ho", "st")
    second: Cfg = {**first, name: "x"}
    print(first, second, second["host"], len(second), list(second))
    other = joined("ot", "her")
    third: Cfg = {**second, other: "y"}
    print(third, list(third))
    third["port"] = 2
    print(third, second)


main()
