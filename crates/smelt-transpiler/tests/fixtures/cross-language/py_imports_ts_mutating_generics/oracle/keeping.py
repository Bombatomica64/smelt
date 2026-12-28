from typing import TypeVar

T = TypeVar("T")


def keepLater(value: T, seen: list[T]) -> T | None:
    seen.append(value)
    return value if len(seen) > 1 else None


def keepPair(value: T, seen: list[T]) -> tuple[T, bool]:
    seen.append(value)
    later = value if len(seen) > 1 else None
    return (value, later is not None)


class Shelf:
    def __init__(self) -> None:
        self.first: str | None = None

    def keep(self, name: str) -> str | None:
        before = self.first
        self.first = name
        return before

    def merge(self, other: str) -> str | None:
        return None if self.first is None else self.first + other
