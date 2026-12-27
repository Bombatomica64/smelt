# ruff: noqa: UP031
"""`template % values` where only running tells what is formatted."""

from typing import Any


class Shape:
    def __init__(self, name: str) -> None:
        self.name = name

    def __str__(self) -> str:
        return f"shape {self.name}"


def told(template: str, value: Any) -> str:
    try:
        return template % value
    except (TypeError, ValueError, KeyError) as error:
        return f"{type(error).__name__}: {error}"


pair = (1, "two")
one: Any = 7
many: Any = (1, 2.5)
print("%d|%s" % pair, "%05d" % one, "%d and %.2f" % many, "%s and %s" % many)
print("[%*d]" % (6, 42), "[%*d]" % (-6, 42), "[%-*s]" % (5, "ab"))
print("%d %s" % (one, one), "%(a)d %(b)s" % {"a": one, "b": None})
mapping: Any = {"a": 3, "b": "x"}
print("%(a)04d-%(b)s" % mapping)
either: int | str = 5
print("%d" % either, "%s" % either)
print(told("%s", Shape("round")), told("%s and %s", (Shape("a"), 2)))
print(
    told("%d", "text"), told("%d %d", (1,)), told("%s", (1, 2)), told("%(k)s", {"a": 1})
)
print(told("%5.1f%%", 12.345), told("%x", 255), told("%q", 1))
template = "%s=%r"
line = template % ("key", "value")
print(line.upper(), len(line))
