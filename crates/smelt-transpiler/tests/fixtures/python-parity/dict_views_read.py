from collections.abc import Iterable


def total(xs: Iterable[int]) -> int:
    return sum(xs)


def show(rows: Iterable[Iterable[str]]) -> None:
    for row in rows:
        print("|".join(row))


def main() -> None:
    d = {"a": 1, "b": 2}
    k = list(d.keys())
    k.append("c")
    k2 = [*d.keys()]
    k2.append("d")
    print(k, k2, total(d.values()), total(d.values()) + len(d.items()))
    show([d.keys(), {"z": 1}.keys()])
    names = d.keys()
    show([names, ["q"]])
    print(
        dict(zip(d.keys(), d.values())), list(enumerate(names)), list(reversed(names))
    )
    first, *rest = d.items()
    print(first, rest, *names, sep=";")
    x, y = names
    print(x, y, next(iter(names)), min(names), any(v > 1 for v in d.values()))
    s = {"m"}
    s.update(names)
    s |= d.keys()
    print(
        sorted(s),
        "a" in d.keys(),
        1 in d.values(),
        ("a", 1) in d.items(),
        {}.keys(),
        d.keys() in [["a"]],
    )
    vals = d.values()
    print(vals, max(vals), [v * 2 for v in vals], {v for v in vals} == {1, 2})
    lone = d.keys() or ["none"]
    print(list(lone))


main()
