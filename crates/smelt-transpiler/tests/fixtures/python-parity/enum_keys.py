"""Members of an `Enum` as dictionary keys and set members, and lookups by name."""

from enum import Enum


class Paint(Enum):
    RED = 1
    CRIMSON = 1
    BLUE = 2
    NAVY = BLUE


print(Paint["RED"], Paint.CRIMSON, Paint["CRIMSON"] is Paint.RED, len(Paint), Paint.NAVY.name, [c.name for c in Paint])
key = "GREEN"
try:
    print(Paint[key])
except KeyError as error:
    print(repr(error))


class Color(Enum):
    RED = 1
    BLUE = 2


names = {Color.RED: "r", Color.BLUE: "b"}
print(names[Color.RED], names, Color.BLUE in names, names.get(Color(2)))


class Shade(Enum):
    RED = 1
    BLUE = 2


titles: dict[Shade, str] = {Shade.RED: "r"}
titles[Shade.BLUE] = "b"
print(titles, titles[Shade.BLUE], Shade.RED in titles, {Shade.RED, Shade.RED}, list(titles))
