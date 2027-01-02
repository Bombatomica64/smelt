"""Functions named before the names they read are bound, and run before or after."""

from typing import Callable


def scaled(count: int) -> float:
    total = 0.0
    try:
        for index in range(count):
            total += index * RATE
    except ValueError:
        return -1.0
    return total


def limit() -> int:
    return LIMIT


def chosen() -> int:
    return pick()


HANDLERS: list[Callable[[], int]] = [limit]
TABLE = {"scaled": scaled, "other": scaled}
RATE = 0.5
print(TABLE["scaled"](4))


def early() -> str:
    try:
        return str(HANDLERS[0]())
    except NameError as error:
        return f"NameError: {error}"


print(early())
LIMIT = 3
print(early())

pick: Callable[[], int] = limit
try:
    print(chosen())
except NameError as error:
    print("NameError:", error)


def deep() -> int:
    return DEPTH


pick = deep
try:
    print(chosen())
except NameError as error:
    print("NameError:", error)
DEPTH = 9
print(chosen())
