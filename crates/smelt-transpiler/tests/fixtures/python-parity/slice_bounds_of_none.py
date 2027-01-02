"""Slices whose bounds may be `None` or have no static type."""

from typing import Any, Optional


class Place:
    def __init__(self, at: int) -> None:
        self.at = at

    def __index__(self) -> int:
        print("index", self.at)
        return self.at


class Page:
    def __init__(self, text: str, rows: list[int]) -> None:
        self.text = text
        self.rows = rows

    def part(self, low: int | None, high: int | None) -> tuple[str, list[int]]:
        return self.text[low:high], self.rows[low:high]


def stepped(items: list[int], low: int | None, high: int | None, step: int | None) -> list[int]:
    return items[low:high:step]


def asked(name: str, value: Any) -> Any:
    print("asked", name)
    return value


def rows() -> list[int]:
    print("rows")
    return [1, 2, 3, 4, 5]


def paged(items: list[int], size: int | None) -> int:
    total = 0
    for start in range(0, len(items), size or len(items)):
        total += sum(items[start : None if size is None else start + size])
    return total


numbers = [0, 1, 2, 3, 4, 5]
bounds: list[int | None] = [None, 0, 2, -2, 9, -9, 10**30, -(10**30)]
for step in (None, 1, 2, -1, -3):
    print(step, [stepped(numbers, low, high, step) for low in bounds for high in bounds])
print(Page("héllo", numbers).part(None, 2), Page("héllo", numbers).part(-2, None))
print(rows()[asked("low", Place(1)) : asked("high", None) : asked("step", Place(2))])
try:
    print(rows()[asked("low", "x") : asked("high", 2)])
except TypeError as error:
    print("TypeError:", error)
try:
    print(stepped(numbers, None, None, 0))
except ValueError as error:
    print("ValueError:", error)
print(paged(numbers, 4), paged(numbers, None))


def trimmed(items: list[int], low: Optional[int], high: Any) -> list[int]:
    del items[low:high]
    items[high:low] = [7, 8]
    return items


print(trimmed([1, 2, 3, 4, 5], None, 2), trimmed([1, 2, 3, 4, 5], 1, None))
mixed: list[Any] = [1, "a", None]
print(mixed[:asked("end", 2)], "abc"[asked("from", -2) :])
