from collections.abc import Iterator


def pairs() -> Iterator[tuple[int, ...]]:
    yield (1, 2)
    yield (3, 4, 5)


def main() -> None:
    try:
        print([a + b for a, b in pairs()])
    except ValueError as error:
        print(error)
    rows: list[tuple[int, ...]] = [(1, 2, 3), (4,)]
    for head, *tail in rows:
        print(head, tail)
    print([(head, tail) for head, *tail in rows])
    print({a: b for a, b in [(1, "x"), (2, "y")]}, {a for a, b in rows[:0]})
    deep: list[tuple[str, tuple[int, ...]]] = [("a", (1, 2))]
    print([name * low + str(high) for name, (low, high) in deep])
    frozen: list[frozenset[int]] = [frozenset([1]), frozenset([7, 8])]
    try:
        for (only,) in frozen:
            print(only)
    except ValueError as error:
        print(error)
    print(sum(a * b for a, b in rows[:0]), list(a for a, b, c in rows[:1]))
    kept: list[tuple[int, ...]] = []
    for each in [(1,), (1, 2)]:
        kept.append(each)
    print(kept)
    chosen: dict[str, tuple[int, ...]] = {}
    for each in [(1,), (1, 2)]:
        chosen[str(len(each))] = each
    print(chosen)


main()
