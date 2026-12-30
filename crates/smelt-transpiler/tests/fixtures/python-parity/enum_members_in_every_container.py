"""Lists, dictionaries, sets, nested lists, fields and callables keep a `StrEnum` member."""

from collections.abc import Callable
from enum import StrEnum


class Color(StrEnum):
    RED = "red"
    BLUE = "blue"


def kinds(items: list[str]) -> list[bool]:
    return [isinstance(item, Color) for item in items]


def by_name(table: dict[str, str]) -> list[str]:
    return [
        f"{key}={value!r}" for key, value in table.items() if isinstance(value, Color)
    ]


def nested(groups: list[list[str]]) -> int:
    return len([item for group in groups for item in group if isinstance(item, Color)])


def apply(function: Callable[[str], bool], value: str) -> bool:
    return function(value)


def is_color(value: str) -> bool:
    return isinstance(value, Color)


def seen(values: set[str]) -> list[bool]:
    return sorted(isinstance(value, Color) for value in values)


class Store:
    def __init__(self) -> None:
        self.items: list[str] = []

    def add(self, item: str) -> None:
        self.items.append(item)

    def colors(self) -> int:
        return len([item for item in self.items if isinstance(item, Color)])


HANDLERS: dict[str, Callable[[str], bool]] = {"color": is_color}
PAIR: tuple[Callable[[str], bool], str] = (is_color, "x")

print(kinds(["red", Color.RED]))
print(by_name({"a": Color.BLUE, "b": "blue"}))
print(nested([["red"], [Color.RED, Color.BLUE]]))
print(apply(is_color, Color.RED), apply(is_color, "red"))
print(seen({"x", Color.RED}))
store = Store()
store.add(Color.RED)
store.add("red")
print(store.colors(), store.items)
print(HANDLERS["color"](Color.RED), PAIR[0](Color.RED))
kept: list[str] = [Color.RED]
other = kept
other.append("plain")
print(kept, len(kept), kinds(kept))
