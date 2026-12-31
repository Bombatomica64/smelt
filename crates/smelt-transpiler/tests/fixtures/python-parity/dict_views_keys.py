def main() -> None:
    f = {1.5: "x"}
    f_keys = f.keys()
    f[2.5] = "y"
    b = {True: 1}
    bk = b.keys()
    b[False] = 2
    t = {(1, "a"): 1}
    tk = t.items()
    t[(2, "b")] = 2
    o: dict[int | None, int] = {None: 1}
    ok = o.keys()
    o[3] = 3
    print(f_keys, bk, tk, ok, {}.keys())
    print(tuple(ok), tuple(frozenset({1})), list(tk))


main()
