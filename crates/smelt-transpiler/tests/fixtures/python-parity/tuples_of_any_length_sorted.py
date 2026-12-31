def main() -> None:
    rows: list[tuple[int, ...]] = [(3, 1), (1,), (1, 0, 5), ()]
    print(sorted(rows), max(rows), min(rows, key=len))
    rows.sort(reverse=True)
    print(rows)
    mixed: list[tuple[int, str | None]] = [(2, None), (1, "a")]
    print(sorted(mixed))
    try:
        print(sorted([(1, "a"), (1, None)], key=lambda row: row))
    except TypeError as error:
        print("TypeError", error)
    try:
        bad: list[tuple[int, str | None]] = [(1, "a"), (1, None)]
        bad.sort(key=lambda row: (row[0], row[1] or ""))
        print(bad)
    except TypeError as error:
        print("TypeError", error)
    words = ["pear", "fig", "apple"]
    ranked = sorted((len(word), word) for word in words)
    print(ranked)
    best, *rest = ranked
    print(best, rest)
    print(
        [word for _, word in ranked], sorted(enumerate(words), key=lambda each: each[1])
    )
    print(
        sorted(zip([3, 1, 2], "abc")),
        sorted(zip(words, [2, 2, 1]), key=lambda pair: pair[1]),
    )
    groups: dict[tuple[str, int], list[int]] = {("b", 1): [1], ("a", 2): [2]}
    for (name, number), values in sorted(groups.items()):
        print(name, number, values)
    print(sorted(groups), sorted(set([(2, 1), (1, 2)])))


main()
