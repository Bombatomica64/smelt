"""A tuple is a set member and a dict key by value, at the types of its items."""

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


def bools_in_int_slots() -> None:
    flag: bool = len("ab") == 2
    seen: set[tuple[int, str]] = {(1, "a"), (0, "b")}
    seen.add((flag, "a"))
    seen.add((flag, "c"))
    print(len(seen), sorted(seen), (1, "c") in seen, (flag, "a") in seen, (not flag, "b") in seen)
    seen.discard((flag, "a"))
    print(sorted(seen))
    numbers: set[int] = {5}
    numbers.add(flag)
    numbers.add(1)
    print(sorted(numbers), 1 in numbers, flag in numbers)


def counted(word: str) -> tuple[int, str]:
    return (len(word), word[:1])


def ints_in_float_slots() -> None:
    seen: set[tuple[float, str]] = {counted("x"), (2.5, "y")}
    seen.add(counted("x"))
    seen.add(counted("zz"))
    print(len(seen), (1.0, "x") in seen, (2.0, "z") in seen, (1.0, "y") in seen)
    seen.discard((1.0, "x"))
    print(len(seen), seen == {(2.0, "z"), (2.5, "y")})
    maybe: set[tuple[float, str] | None] = {None}
    maybe.add(counted("x"))
    print(len(maybe), (1.0, "x") in maybe)
    places: dict[tuple[float, str], int] = {counted("x"): 1}
    places[counted("x")] = 2
    places[counted("zz")] = 3
    places[(1.0, "x")] += 5
    print(len(places), places[(1.0, "x")], places[(2.0, "z")], (1.0, "z") in places)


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


def main() -> None:
    ints()
    other_items()
    floats()
    numbers_are_one_key()
    bools_in_int_slots()
    ints_in_float_slots()
    dict_keys()


main()
