"""Exceptions in unions with other values: equal only to themselves."""

import re


class AppError(Exception):
    pass


class Coded(AppError):
    def __init__(self, code: int) -> None:
        super().__init__(code)
        self.code = code


def by_number(one: list[Exception | int], two: list[Exception | int]) -> bool:
    return one == two


def by_class(
    one: list[ValueError | KeyError | str], two: list[ValueError | KeyError | str]
) -> bool:
    return one == two


def alike(one: ValueError | KeyError, two: Exception | None) -> bool:
    return one == two


def coded(one: list[Coded | int], two: list[Coded | int]) -> bool:
    return one == two


def matched(
    one: list[re.Match[str] | str | None], two: list[re.Match[str] | str | None]
) -> bool:
    return one == two


first, second = ValueError("a"), KeyError("a")
print(
    by_number([first, 1], [first, 1]),
    by_number([first], [ValueError("a")]),
    by_number([1], [first]),
)
print(
    by_class([first, second, "s"], [first, second, "s"]),
    by_class([first], [second]),
    by_class(["a"], [second]),
)
print(alike(first, first), alike(second, first), alike(first, None))
app = Coded(4)
print(coded([app, 2], [app, 2]), coded([app], [Coded(4)]), coded([4], [app]))
print(by_number([app], [app]), by_number([app], [Coded(4)]))
found = re.match("a", "ab")
print(
    matched([found, "x", None], [found, "x", None]),
    matched([found], [re.match("a", "ab")]),
    matched(["a"], [found]),
)
