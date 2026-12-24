from typing import TypeVar

T = TypeVar("T")


def keepLater(value: T, seen: list[T]) -> T | None:
    seen.append(value)
    return value if len(seen) > 1 else None


def keepPair(value: T, seen: list[T]) -> tuple[T, bool]:
    seen.append(value)
    later = value if len(seen) > 1 else None
    return (value, later is not None)
