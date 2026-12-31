def main() -> None:
    print([(a, r) for a, *r in [(1, 2), (3, 4)]])
    for i, (h, *t) in enumerate([("a", "b", "c"), ("d",)]):
        print(i, h, t)
    for i, (h, *t) in enumerate([("a", "b", "c"), ("d", "e", "f")]):
        print(i, h, t)
    print(
        list((a, r) for a, *r in [(1, 2), (3, 4)]), sum(len(r) for _, *r in [(1, 2, 3)])
    )
    print(
        [(a, m, z) for a, *m, z in [(1, 2, 3, 4)]], [(a, m, z) for a, *m, z in [(1, 4)]]
    )
    print({k: v for k, (_, *v) in {"x": (1, 2), "y": (3, 4)}.items()})
    print(
        [(a, b, c) for a, (b, *c) in [(1, ("x", "y", "z"))]],
        {tuple(r) for _, *r in [(1, 2), (3, 4)]},
    )
    for x, (y, *z), *w in [(1, (2, "a", 3), 4.5, "e")]:
        print(x, y, z, w)
    rows = [("n", 1, 2), ("m", 3, 4)]
    for name, *values in rows:
        values.append(9)
        print(name, values)
    i, (first, *rest) = 1, (2, 3, 4)
    print(i, first, rest)
    a = 7
    print([a for a, *_ in rows], a)


main()
