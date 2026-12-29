"""A slot declared `str` that is asked for its class and for nothing else, beside slots of the same class that are not."""

from enum import StrEnum


class Color(StrEnum):
    RED = "red"


class Size(StrEnum):
    BIG = "big"


def is_color(value: str) -> bool:
    return isinstance(value, Color)


def is_member(value: str) -> bool:
    return isinstance(value, (Color, Size))


def is_long(value: str) -> bool:
    return len(value) > 3


def by_either(flag: bool) -> tuple[bool, bool]:
    question = is_color if flag else is_long
    return question(Color.RED), question("green")


def picked(flag: bool) -> str:
    if flag:
        return Color.RED
    return "red"


def passed_on(flag: bool) -> str:
    return picked(flag)


def shout(name: str) -> str:
    return name.upper()


def kind(value: str) -> str:
    match value:
        case Color():
            return "color"
        case _:
            return "text"


def later(is_set: bool) -> tuple[bool, bool, str]:
    label = "none"
    before = isinstance(label, Color)
    if is_set:
        label = Color.RED
    return before, isinstance(label, Color), label.title()


chosen = "none"


def choose(name: str) -> None:
    global chosen
    chosen = name


def is_chosen() -> bool:
    return isinstance(chosen, Color)


print(is_color(Color.RED), is_color("red"), is_color(Size.BIG))
print(is_member(Color.RED), is_member(Size.BIG), is_member("big"))
print(shout(Color.RED), shout("a"))
print(kind(Color.RED), kind("red"), kind(Size.BIG))
print(by_either(True), by_either(False))
print(isinstance(picked(True), Color), isinstance(picked(False), Color))
print(isinstance(passed_on(True), Color), isinstance(passed_on(False), Color))
print(later(True), later(False))
print(is_chosen())
choose(Color.RED)
print(is_chosen(), chosen.upper())
