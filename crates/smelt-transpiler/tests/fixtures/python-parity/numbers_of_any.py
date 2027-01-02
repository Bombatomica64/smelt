# `round`, `min`, `max` and `abs` of values that have no type.
from collections.abc import Callable
from typing import Any


def untyped(value: Any) -> Any:
    return value


class Price:
    def __init__(self, cents: int) -> None:
        self.cents = cents

    def __round__(self, digits: int | None = None) -> str:
        return f"{self.cents} at {digits}"


def told(value: Any) -> Any:
    print("read", value)
    return value


for value in (2.5, 3.5, -2.5, 2.675, 7, -3, True, 1e22, 0.0):
    number = untyped(value)
    print(round(number), round(number, 1), round(number, 2), round(number, -1), round(number, None), abs(number))
print(round(2.345, untyped(2)), round(1234, untyped(-2)), round(untyped(2.5), 2**70), round(untyped(2.5), -(2**70)))
print(round(untyped(Price(5))), round(untyped(Price(6)), 2))
row: dict[str, Any] = {"low": 1, "high": 2.5, "name": "pear", "score": 0.126}
print(max(row["low"], row["high"]), min(row["low"], row["high"]), max(0, row["low"]), min(row["high"], 2, 9.5))
print(max(row["low"], 1.0), max(1.0, row["low"]), min(1, untyped(True)), max("apple", row["name"]))
print(round(row["score"] * 100, 1), max(untyped([3, 1, 2])), min(untyped((3, 1, 2))), max(untyped("hello")))
print(max(told(1), told(3), told(2)), min(row["low"], 5, key=lambda value: -value))
total: float = max(row["high"], 1.0) + 1
print(total)
calls: list[Callable[[], None]] = [
    lambda: print(round(untyped("a"))),
    lambda: print(round(untyped([1]), 1)),
    lambda: print(round(untyped(None))),
    lambda: print(round(1.5, untyped("a"))),
    lambda: print(round(untyped(1), untyped(1.5))),
    lambda: print(round(untyped(float("nan")))),
    lambda: print(round(untyped(float("inf")))),
    lambda: print(max(1, untyped("a"))),
    lambda: print(min(untyped("a"), 1)),
    lambda: print(max(untyped([]))),
    lambda: print(abs(untyped("a"))),
]
for call in calls:
    try:
        call()
    except (TypeError, ValueError, OverflowError) as error:
        print(type(error).__name__, error)
