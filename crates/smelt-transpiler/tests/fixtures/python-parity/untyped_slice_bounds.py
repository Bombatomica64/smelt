"""Slices whose bounds have no static type, or may be `None`."""

from typing import Any, Optional


def text_part(text: str, low: Any, high: Any, step: Any = None) -> str:
    return text[low:high:step]


def list_part(items: list[int], low: Any, high: Any) -> list[int]:
    return items[low:high]


def first(text: str, count: Optional[int] = None) -> str:
    return text[:count]


print(text_part("abcdef", 1, 3), text_part("abcdef", None, -1), text_part("abcdef", None, None, -2))
part = list_part([1, 2, 3, 4], 1, None)
part.append(9)
print(part, sum(part), list_part([1, 2, 3], -2, True))
print(first("héllo"), first("héllo", 2), "abc"[None:2])
for bad in ("x", 1.5):
    try:
        print(list_part([1, 2], bad, 2))
    except TypeError as error:
        print("TypeError:", error)
try:
    print(text_part("abc", 0, 2, 0))
except ValueError as error:
    print("ValueError:", error)
