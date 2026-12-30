"""A name that an unpacking first gives a text."""

from enum import StrEnum


class Color(StrEnum):
    RED = "red"


def main() -> None:
    a, b = "x", 1
    print(a)
    a = Color.RED
    print([a], b)
    c, (d, e) = Color.RED, ("k", Color.RED)
    print([c, d, e])
    for name, other in [("p", Color.RED), ("q", "r")]:
        shown = [name, other]
        name = Color.RED
        print(shown, [name])


main()
a, b = "x", 1
a = Color.RED
print([a], b)
