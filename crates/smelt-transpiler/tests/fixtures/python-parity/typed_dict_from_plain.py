"""A `TypedDict` made from a plain dictionary, in a program that has every type."""

from typing import TypedDict


class Size(TypedDict, total=False):
    width: int
    height: int


def sized(given: dict[str, int]) -> Size:
    return {**given}


def main() -> None:
    given = {"height": 2, "depth": 3}
    size = sized(given)
    print(size, list(size), size.get("width"), size["height"])
    size["width"] = 1
    print(size, given)
    both: Size = {**given, "height": 9}
    print(both)


main()
