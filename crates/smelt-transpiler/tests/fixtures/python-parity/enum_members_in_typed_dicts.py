"""A list in a `TypedDict` keeps the text alone (`docs/python-differences.md`)."""

from enum import StrEnum
from typing import TypedDict


class Color(StrEnum):
    RED = "red"


class Shape(TypedDict):
    names: list[str]
    label: str


kept: list[str] = ["a"]
shape: Shape = {"names": kept, "label": Color.RED}
shape["names"].append(Color.RED)
kept.append("z")
print(shape["names"], kept, shape["label"] == "red")
print(shape, "red" in kept, kept.index("red"), sorted(kept))
