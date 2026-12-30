def main() -> None:
    floats: set[float] = {0.0, -0.0, 1.0, 2.5}
    print(len(floats), 1.0 in floats, 0.0 in floats)
    pairs: set[tuple[int, float]] = {(1, 0.0), (1, -0.0), (True, 0.0), (2, 0.5)}
    print(len(pairs), (1, 0.0) in pairs, (2, 0.25) in pairs)
    mixed: set[int | float | str] = {1, 1.0, True, "1", 2, 2.5}
    print(len(mixed), 1.0 in mixed, "1" in mixed, 2.0 in mixed, 3 in mixed)
    absent: set[float | None] = {None, 0.0, -0.0}
    print(len(absent), None in absent)
    keyed: dict[int | str, int] = {1: 10, "1": 20}
    keyed[True] = 30
    keyed["1"] = 40
    print(keyed, keyed[1], keyed.get("2"))
    by_pair: dict[tuple[float, str], int] = {(0.0, "a"): 1}
    by_pair[(-0.0, "a")] = 2
    by_pair[(1.0, "a")] = 3
    print(by_pair, (1.0, "b") in by_pair)
    del by_pair[(0.0, "a")]
    print(by_pair)
    big = 2**53
    exact: set[int | float] = {big + 1, float(big)}
    print(len(exact), big in exact, big + 1 in exact)
    nested: set[frozenset[float]] = {frozenset({1.0, 2.0}), frozenset({2.0, 1.0}), frozenset({3.0})}
    print(len(nested), frozenset({3.0}) in nested)
    sized: dict[tuple[float, ...], str] = {(1.0, 2.0): "two", (1.0,): "one"}
    print(sized[(1.0, 2.0)], sized.get((2.0,)))
    print(float("nan") in {1.0})


main()
