# `tuple[T, ...]`: a tuple whose length its type does not say.


def primes(count: int) -> tuple[int, ...]:
    found: list[int] = []
    number = 2
    while len(found) < count:
        if all(number % prime for prime in found):
            found.append(number)
        number += 1
    return tuple(found)


def chosen(full: bool) -> tuple[int, ...]:
    # Each literal has a length of its own; the declared type has none.
    if full:
        return (4, 5, 6)
    return ()


def perhaps(found: bool) -> tuple[int, ...] | None:
    return (1, 2) if found else None


def slices(numbers: tuple[int, ...]) -> None:
    print(numbers, len(numbers), numbers[0], numbers[-1])
    print(numbers[1:3], numbers[:-1], numbers[::-1], numbers[::2], numbers[9:])
    print(numbers + (99,), numbers[:2] * 2, numbers[:1] * 0)


def reads(numbers: tuple[int, ...]) -> None:
    print(3 in numbers, 4 in numbers, numbers.count(2), numbers.index(5))
    print(sum(numbers), max(numbers), sorted(numbers, reverse=True))
    for at, number in enumerate(numbers):
        print(at, number, end=";")
    print()
    first, *rest = numbers
    print(first, rest)
    try:
        print(numbers[50])
    except IndexError as error:
        print("IndexError", error)
    try:
        print(numbers.index(4))
    except ValueError as error:
        print("ValueError", error)


def compares() -> None:
    short: tuple[int, ...] = (1, 2)
    long: tuple[int, ...] = (1, 2, 0)
    empty: tuple[int, ...] = ()
    print(short < long, long < short, short == (1, 2), short != long, empty < short)
    print(empty, (short[0],), bool(empty), bool(short))


def keys() -> None:
    paths: set[tuple[int, ...]] = set()
    for path in [(1,), (1, 2), (1, 2), (1,), (1, 2, 3)]:
        paths.add(path)
    print(len(paths), (1, 2) in paths, (2, 1) in paths, () in paths)
    memo: dict[tuple[int, ...], int] = {(): 0}
    start: tuple[int, ...] = ()
    for step in range(4):
        start = start + (step,)
        memo[start] = memo[start[:-1]] + step
    print(memo)
    print(memo[(0, 1, 2)], memo.get((5,)))
    words: dict[tuple[str, ...], frozenset[tuple[int, ...]]] = {}
    words[("a", "b")] = frozenset([(1, 2), (1, 2), (3,)])
    print(len(words[("a", "b")]), (3,) in words[("a", "b")])


def floats() -> None:
    row: tuple[float, ...] = (0.5, 1.5)
    rows: set[tuple[float, ...]] = {row, (0.5, 1.5), (0.5,)}
    print(len(rows), row[::-1], (0.5,) in rows)


def ordered() -> None:
    paths: list[tuple[int, ...]] = [(2,), (1, 5), (), (1,)]
    print(sorted(paths), sorted(paths, reverse=True), min(paths))
    paths.sort()
    pairs = [(2, "b"), (1, "c"), (1, "a")]
    pairs.sort()
    print(paths, pairs)
    pairs.sort(reverse=True)
    halves: list[tuple[float, ...]] = [(0.5, 1.0), (0.5,), (-1.5,)]
    halves.sort()
    print(pairs, halves)


def unpacked(path: tuple[int, ...], numbers: list[int]) -> None:
    a, b, c = path
    print(a, b, c)
    a, b = numbers
    print(a, b)
    first, *rest = path
    print(first, rest)
    steps: list[tuple[int, ...]] = [(1, 2), (3, 4)]
    for left, right in steps:
        print(left + right)
    print([left * right for left, right in steps])
    seen = [0, 0]
    try:
        seen[0], b = path
    except ValueError as error:
        print(error, seen, b)
    try:
        x, y, z = numbers
        print(x, y, z)
    except ValueError as error:
        print(error)


def grouped() -> None:
    # Keys, values and items of dicts whose keys are not text.
    anagrams: dict[frozenset[str], list[str]] = {}
    for word in ["abc", "cab", "xyz", "bca"]:
        anagrams.setdefault(frozenset(word), []).append(word)
    print(list(anagrams.values()), [sorted(key) for key in anagrams])
    routes: dict[tuple[int, ...], int] = {(1, 2): 3, (): 0, (4,): 1}
    print(list(routes), list(routes.values()), list(routes.items()))
    counts: dict[int, str] = {3: "c", 1: "a"}
    print(list(counts.keys()), list(counts.values()), list(counts.items()))


known = primes(5)
print(chosen(True), chosen(False), perhaps(True), perhaps(False))
unpacked((3, 1, 2), [7, 8])
slices(known)
reads(known)
compares()
keys()
floats()
ordered()
grouped()
