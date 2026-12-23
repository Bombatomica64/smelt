"""A tuple is a set member and a dict key by value, at the types of its items."""

from typing import Any


def as_any(value: Any) -> Any:
    return value


def neighbours(cell: tuple[int, int]) -> set[tuple[int, int]]:
    row, column = cell
    return {(row + down, column + right) for down in range(-1, 2) for right in range(-1, 2)}


def ints() -> None:
    seen: set[tuple[int, int]] = set()
    seen.add((1, 2))
    seen.add((1, 2))
    print((1, 2) in seen, (2, 1) in seen, len(seen), seen)
    other: set[tuple[int, int]] = {(3, 4), (5, 6), (3, 4)}
    seen.add((3, 4))
    print(sorted(seen | other), sorted(seen & other), sorted(seen - other), sorted(seen ^ other))
    print(sorted(seen.union(other)), seen.intersection(other), seen.difference(other))
    print(seen == other, seen == {(3, 4), (1, 2)}, seen != {(3, 4), (1, 2)})
    print({(3, 4)} <= seen, {(3, 4)} < seen, seen < seen, seen >= other, seen.issubset(seen | other))
    print(seen.isdisjoint(other), seen.isdisjoint({(7, 7)}), {(7, 8)}.issuperset(seen))
    seen |= other
    seen.discard((9, 9))
    seen.discard((1, 2))
    seen.remove((3, 4))
    print(seen, len(seen))
    seen.update({(5, 6), (8, 8)})
    seen -= {(8, 8)}
    print(seen)
    print(sorted(neighbours((0, 0))), (1, 1) in neighbours((0, 0)))
    print(len(set([(1, 2), (1, 2), (2, 1)])), len({(x % 2, x % 3) for x in range(20)}))
    big = {(2**80, 1), (2**80, 1), (2**80 + 1, 1)}
    print(len(big), (2**80, 1) in big)


def other_items() -> None:
    words: set[tuple[str, str]] = {("a", "b"), ("a", "b"), ("ab", "")}
    print(len(words), ("a", "b") in words, ("ab", "") in words, ("", "ab") in words)
    flags: set[tuple[bool, str]] = {(True, "x"), (False, "x"), (True, "x")}
    print(len(flags), (False, "x") in flags, (False, "y") in flags)
    maybe: set[tuple[str, int | None]] = {("a", None), ("a", 1)}
    maybe.add(("a", None))
    print(len(maybe), ("a", None) in maybe, ("b", None) in maybe)
    cells: set[tuple[int, int] | None] = {(1, 2), None}
    cells.add((1, 2))
    cells.add(None)
    print(len(cells), (1, 2) in cells, None in cells, (2, 1) in cells)
    nested: set[tuple[tuple[int, str], bool]] = {((1, "x"), True)}
    nested.add(((1, "x"), True))
    print(len(nested), ((1, "x"), True) in nested, ((1, "y"), True) in nested, nested)
    wide: set[tuple[int, str, bool, int]] = {(1, "a", True, 2), (1, "a", True, 2)}
    print(len(wide), (1, "a", True, 2) in wide, (1, "a", True, 3) in wide)
    single: set[tuple[int]] = {(1,), (1,), (2,)}
    print(len(single), (2,) in single)


def floats() -> None:
    points: set[tuple[float, float]] = {(1.0, 2.0), (3.5, 4.0), (1.0, 2.0)}
    points.add((0.0, 1.0))
    points.add((-0.0, 1.0))
    print(len(points), (1.0, 2.0) in points, (-0.0, 1.0) in points, (3.5, 4.5) in points)
    print(points == {(0.0, 1.0), (3.5, 4.0), (1.0, 2.0)}, sorted(points))
    nan = float("nan")
    missing = (nan, 1.0)
    points.add(missing)
    points.add(missing)
    print(len(points), missing in points)
    triples: set[tuple[int, float, str]] = {(1, 0.5, "a"), (1, 0.5, "a"), (1, 0.5, "b")}
    triples.discard((1, 0.5, "b"))
    print(len(triples), (1, 0.5, "a") in triples)


def numbers_are_one_key() -> None:
    mixed: set[tuple[int | float | bool, int]] = {(1, 0), (1.0, 0), (True, 0), (2.5, 0)}
    print(len(mixed), (1, 0) in mixed)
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


def dict_keys() -> None:
    cells: dict[tuple[int, int], str] = {(1, 2): "a"}
    cells[(1, 2)] = "b"
    print(cells, (1, 2) in cells, (2, 1) in cells)
    places: dict[tuple[float, float], int] = {}
    places[(1.0, 2.0)] = 1
    places[(1.0, 2.0)] = 2
    places[(-0.0, 0.0)] = 3
    print(len(places), places[(1.0, 2.0)], places[(0.0, 0.0)], (1.5, 2.0) in places)
    weights: dict[tuple[int, float], str] = {(1, 2.0): "a", (1, 2.5): "b"}
    weights[(1, 2.0)] = "c"
    print(weights[(1, 2.0)], len(weights), (1, 2.5) in weights, (2, 2.0) in weights)
    counts: dict[Any, int] = {(1, 2): 1, (1.0, 2): 2, 1: 3, True: 4}
    print(len(counts), counts[as_any((1, 2))], counts[as_any(1.0)])


def main() -> None:
    ints()
    other_items()
    floats()
    numbers_are_one_key()
    dynamic_lookups()
    dict_keys()


main()
