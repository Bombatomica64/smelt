"""A tuple that is an `Any` matches a set member or a dict key by value."""

from typing import Any


def as_any(value: Any) -> Any:
    return value


def anything_is_a_member() -> None:
    anything: set[Any] = {1, 1.0, True, 2, "1", None, (1, 2), (1.0, 2), (True, 2), ((1, 2), "a")}
    print(len(anything), as_any(1.0) in anything, as_any((1, 2.0)) in anything, as_any(((1.0, 2), "a")) in anything)
    anything.add((1, 2))
    anything.add((9, 9))
    anything.discard((1.0, 2.0))
    print(len(anything), as_any((1, 2)) in anything, as_any((9, 9)) in anything)
    objects: set[object] = {(1, "a"), (1, "a"), (True, "a")}
    print(len(objects))


def dynamic_lookups() -> None:
    typed: set[tuple[int, int]] = {(1, 2), (3, 4)}
    print(as_any((1, 2)) in typed, as_any((1.0, True)) in typed, as_any((3.0, 4)) in typed)
    print(as_any("a") in typed, as_any((1.5, 2)) in typed, as_any((1, 2, 3)) in typed)
    typed.discard(as_any("a"))
    typed.discard(as_any((1.0, 2)))
    typed.add(as_any((5, 6)))
    print(sorted(typed))
    exact: set[tuple[float, int]] = {(2.0**53, 1)}
    print(as_any((2**53, 1)) in exact, as_any((2**53 + 1, 1)) in exact)
    first: tuple[int, int] | None = (3, 4) if len(typed) > 1 else None
    print(first in typed)


def anything_is_a_key() -> None:
    counts: dict[Any, int] = {(1, 2): 1, (1.0, 2): 2, 1: 3, True: 4}
    print(len(counts), counts[as_any((1, 2))], counts[as_any(1.0)])


def main() -> None:
    anything_is_a_member()
    dynamic_lookups()
    anything_is_a_key()


main()
