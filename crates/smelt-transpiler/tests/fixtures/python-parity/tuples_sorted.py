from operator import itemgetter


def main() -> None:
    pairs: list[tuple[str, int]] = [("b", 2), ("a", 3), ("a", 1)]
    pairs.sort()
    print(pairs)
    print(sorted(pairs, reverse=True), min(pairs), max(pairs))
    print(sorted(pairs, key=lambda pair: pair[1]))
    print(sorted(pairs, key=lambda pair: (-pair[1], pair[0])))
    print(sorted(pairs, key=itemgetter(1)), sorted(pairs, key=itemgetter(1, 0)))
    pairs.sort(key=lambda pair: pair[0], reverse=True)
    print(pairs)
    counts: dict[str, int] = {"x": 2, "y": 5, "z": 2}
    print(sorted(counts.items(), key=lambda item: (-item[1], item[0])))
    print(sorted(counts.items()), max(counts.items(), key=lambda item: item[1]))
    for name, count in sorted(counts.items(), key=lambda item: item[1], reverse=True)[
        :2
    ]:
        print(name, count)
    nested: list[tuple[tuple[int, int], str]] = [
        ((1, 2), "b"),
        ((1, 1), "c"),
        ((0, 9), "a"),
    ]
    nested.sort()
    print(nested, nested[0] < nested[1], (1, "a") < (1, "b"))
    floats: list[tuple[float, str]] = [(2.5, "b"), (1.0, "z"), (2.5, "a")]
    print(sorted(floats), min(floats)[1])
    lists: list[list[int]] = [[2, 1], [1, 5], [1]]
    print(sorted(lists), max(lists))
    flags: list[tuple[bool, str]] = [(True, "a"), (False, "b")]
    print(sorted(flags))


main()
