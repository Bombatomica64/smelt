"""A value of another type, put in a typed container through an `Any`."""

from typing import Any


def append(target: Any, value: Any) -> None:
    target.append(value)


def put(target: Any, key: Any, value: Any) -> None:
    target[key] = value


def grow(target: Any, more: Any) -> None:
    target += more


def first(xs: list[int]) -> int:
    return xs[0] + 1


def show(value: object) -> None:
    print(value)


def each(values: Any) -> None:
    for value in values:
        print("each", value)


def total(xs: list[int]) -> int:
    result = 0
    for x in xs:
        result += x
    return result


def guarded(xs: list[int]) -> str:
    try:
        return str(total(xs))
    except TypeError:
        return "refused"


def direct(xs: list[int]) -> str:
    try:
        y = 0
        for x in xs:
            y += x
        return str(y)
    except TypeError:
        return "refused"


def item(xs: list[int], at: int) -> str:
    try:
        return str(xs[at] + 1)
    except TypeError:
        return "refused"


def lists() -> None:
    xs = [1, 2]
    append(xs, "s")
    print(xs, len(xs), xs == [1, 2], xs == [1, 2, 3])
    show(xs)
    each(xs)

    try:
        for x in xs:
            print(x + 0)
    except TypeError:
        print("refused")
    print(first(xs), guarded(xs), direct(xs))
    print(item(xs, 0), item(xs, 1), item(xs, 2), item(xs, -1))
    xs.append(3)
    xs[0] = 7
    print(xs)
    xs[2] = 5
    print(xs, guarded(xs), direct(xs), sum(xs))
    put(xs, 1, None)
    print(xs)
    xs[1] = 2
    print(xs, sum(xs))
    grow(xs, ["a", 2.5])
    print(xs, len(xs))
    target: Any = xs
    target.insert(0, "head")
    target.extend([[1], (2, "x")])
    print(xs)
    print(1 in xs, 7 in xs, bool(xs))
    ys = xs
    print(ys is xs, ys == xs)


def dicts() -> None:
    d = {"a": 1}
    put(d, "b", "text")
    print(d, len(d), d["a"], "b" in d, d == {"a": 1})
    for k in d:
        print(k)
    for k, v in d.items():
        print(k, v)
        break
    put(d, 5, 6)
    print(d)
    d["a"] = 10
    d["c"] = 3
    print(d)
    try:
        print(d["b"] + 1)
    except TypeError:
        print("refused")
    try:
        print(d["zz"])
    except KeyError as error:
        print("missing", error)
    d["b"] = 2
    print(d)
    a: Any = d
    del a[5]
    print(d, sum(d.values()), sorted(d))
    a.update({"q": None})
    a.setdefault("r", []).append(1)
    print(d, list(d))


def sets() -> None:
    s = {1, 2}
    a: Any = s
    a.add("x")
    print(len(s), 1 in s, 3 in s, s == {1, 2}, sorted([str(v) for v in a]))
    s.add(3)
    s.discard(1)
    print(len(s), 3 in s, 1 in s)
    a.remove("x")
    print(sorted(s), sum(s))


lists()
dicts()
sets()
