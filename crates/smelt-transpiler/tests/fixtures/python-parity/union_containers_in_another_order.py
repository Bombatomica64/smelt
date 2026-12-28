"""Sets and dictionaries of a union compare what they hold, in whatever order it was put in."""


def of_operators() -> None:
    a = {1.5} | {2}
    b = {2, 1.5}
    c = {1.5, 2}
    d: set[float] = {1.5, 2}
    e: set[int | float] = {2, 1.5}
    print(b == c, a == c, a == b, d == b, e == b, a == d, a == e)
    print(2 in a, 2.0 in a, 2.0 in b, a <= b, b <= a, a - b, len(a | b), len(a & d))
    print([1.5] + [2] == [1.5, 2], [1.5] + [2] == [1.5, 2.0])
    print({1.5: "a"} | {2: "b"} == {2: "b", 1.5: "a"})
    print({True} | {2} == {1, 2}, {"a"} | {1} == {1, "a"})


def of_displays() -> None:
    print({2, 1.5} == {1.5, 2}, {1, "a"} == {"a", 1})
    print({1.5: 1, 2: 2} == {2: 2, 1.5: 1}, {1: 1, "a": 2} == {"a": 2, 1: 1})
    x: set[int | str] = {1, "a"}
    y: set[str | int] = {"a", 1}
    print(x == y, [1, "a"] == [1, "a"], [1, 2.5] == [1.0, 2.5])


def of_operations() -> None:
    x: set[int | str] = {1, "a", 2}
    y: set[str | int] = {"a", 1}
    print(
        y <= x,
        y < x,
        x >= y,
        x <= y,
        x - y,
        sorted(str(i) for i in x & y),
        len(x | y),
        len(x ^ y),
    )
    print(
        x.isdisjoint(y),
        y.issubset(x),
        x.issuperset(y),
        x.difference(y),
        len(x.intersection(y)),
    )
    k: dict[int | str, int] = {1: 1, "a": 2}
    m: dict[str | int, int] = {"a": 2, 1: 1}
    print(k == m, k.keys() == m.keys(), k != m)
    k.update(m)
    x.update(y)
    x |= y
    print(len(k), len(x))
    n: dict[str, int | str] = {"p": 1}
    o: dict[str, str | int] = {"p": 1}
    print(n == o, {1: x} == {1: y | {2}}, [x] == [y | {2}])
    item: int | str = 1
    other: str | int = 1
    print(
        item == other, item in y, other in x, [item] == [other], (item, 1) == (other, 1)
    )
    t: set[tuple[int | str, int]] = {(1, 2)}
    u: set[tuple[str | int, int]] = {(1, 2)}
    print(t == u)


def of_insertions() -> None:
    a: set[int | str] = {1, "a"}
    b: set[int | str] = {"a", 1}
    c: set[int | str] = {1, "a"}
    print(a == b, a == c)
    d: set[str] = {"b", "a"}
    print(d == {"a", "b"})


of_operators()
of_displays()
of_operations()
of_insertions()
