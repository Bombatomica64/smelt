# The methods of a `str` with an argument that has no type.
from collections.abc import Callable
from typing import Any


def untyped(value: Any) -> Any:
    return value


def searched(text: str, part: Any, other: Any) -> None:
    print(text.startswith(part), text.endswith(part), text.replace(part, other))
    print(text.find(part), text.rfind(part), text.count(part), text.split(part))
    print(text.removeprefix(part), text.removesuffix(part), text.strip(part), text.partition(part))


searched("banana", untyped("an"), untyped("-"))
searched("nana", untyped("na"), untyped(""))
row: dict[str, Any] = {"part": "ö", "width": 7, "affixes": ("a", "b"), "none": None}
name = "jörg"
print(name.find(row["part"]) + 1, name.replace(row["part"], "oe").upper())
print("abc".startswith(row["affixes"]), "abc".startswith(row["part"], 0, row["none"]))
print("abc".center(row["width"], "*"), "abc".ljust(row["width"]) + "|", "abc".rjust(row["width"], "·"))
print("7".zfill(row["width"]), "a\tb".expandtabs(row["width"]), "a b c".split(None, untyped(1)))
print("a b c".rsplit(maxsplit=untyped(1)), "a\nb".splitlines(untyped(True)), "aXbX".replace("X", "-", untyped(1)))
length: int = "banana".index(untyped("n"))
print(length * 2)
huge = untyped(2**70)
print("abc".find("c", untyped(0), huge), "abc".startswith("a", -huge), untyped([1, 2, 3])[:huge])
calls: list[Callable[[], None]] = [
    lambda: print("abc".startswith(untyped(1))),
    lambda: print("abc".startswith(untyped(("x", 1)))),
    lambda: print("abc".endswith(untyped(["c"]))),
    lambda: print("abc".replace(untyped(1), "x")),
    lambda: print("abc".replace("x", untyped(None))),
    lambda: print("abc".find("a", untyped("b"))),
    lambda: print("abc".center(untyped("b"))),
    lambda: print("abc".center(5, untyped(3))),
    lambda: print("abc".zfill(untyped(1.5))),
    lambda: print("abc".split(untyped(""))),
    lambda: print("abc".split("b", huge)),
    lambda: print("abc".index(untyped("z"))),
]
for call in calls:
    try:
        call()
    except (TypeError, ValueError, OverflowError) as error:
        print(type(error).__name__, error)
