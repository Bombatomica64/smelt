"""The fields of a `TypedDict` keep the members of a `StrEnum`."""

from enum import StrEnum
from typing import NotRequired, TypedDict


class Color(StrEnum):
    RED = "red"
    BLUE = "blue"


class Shape(TypedDict):
    names: list[str]
    label: str
    note: NotRequired[str]
    extra: NotRequired[list[str]]


class Wide(Shape):
    size: int


Point = TypedDict("Point", {"name": str, "x-y": list[str]})


def label(shape: Shape) -> str:
    return shape["label"]


def rename(shape: Shape, name: str) -> None:
    shape["label"] = name


def main() -> None:
    kept: list[str] = ["a"]
    shape: Shape = {"names": kept, "label": Color.RED}
    shape["names"].append(Color.RED)
    kept.append("z")
    print(shape["names"], kept, repr(label(shape)), "note" in shape)
    print(shape)
    rename(shape, Color.BLUE)
    print(isinstance(shape["label"], Color), isinstance(label(shape), Color))
    shape["note"] = Color.RED
    shape["extra"] = [Color.BLUE, "e"]
    print(repr(shape.get("note")), repr(shape.get("extra")))
    print(shape)
    made = Shape(names=[], label=Color.RED)
    made["names"] += [Color.BLUE]
    print(made)
    wide: Wide = {"names": kept, "label": "w", "size": 1}
    wide["names"].extend([Color.BLUE])
    print(wide, len(kept))
    point: Point = {"name": Color.RED, "x-y": [Color.BLUE]}
    print(point, point["name"] == "red")
    plain: dict[str, list[str]] = {"names": [Color.RED]}
    plain["names"].append("p")
    print(plain)
    for shown in [shape, made]:
        print(shown["label"], [repr(name) for name in shown["names"]])


main()
