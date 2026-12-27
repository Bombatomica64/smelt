"""Changes and copies of typed containers that hold a value of another type."""

from typing import Any


def dictionaries_and_sets() -> None:
    d = {"a": 1}
    slot: Any = d
    slot["b"] = "x"
    print(d.copy(), dict(d))
    d.update({"e": 4})
    print(d)
    d.setdefault("f", 6)
    d["g"] = 7
    print(d, list(d), list(d.values()), list(d.items()), d == {"a": 1}, d != slot)
    print(d.popitem(), d.pop("zz", 0), len(d))
    print("b" in d, bool(d))
    s = {1, 2}
    loose: Any = s
    loose.add("t")
    print(
        len(s | {3}), len(s & {1}), len(s - {1}), len(s ^ {1, 9}), s == {1, 2}, 1 in s
    )
    s.update({5})
    s.symmetric_difference_update({5, 77})
    s.difference_update({77})
    loose.intersection_update({1, 2, "t", 5})
    s.add(6)
    s.discard(1)
    print(len(s), len(set(s)), len(s.copy()), s >= {2}, s.isdisjoint({8}))
    xs = [3, 1]
    ys: Any = xs
    ys.append("z")
    zs = list(xs)
    zs.append(4)
    zs[0] = 8
    print(zs, xs == zs, len(zs), xs[::-1], list(reversed(xs)), xs[0:3:2])
    xs += [5]
    xs[1:2] = [7, 7]
    del xs[0:1]
    print(xs, zs)
    print(sorted([len(str(n)) for n in xs]))


def main() -> None:
    xs = [1, 2, 3]
    a: Any = xs
    a.append("s")
    print(2 in xs, 5 in xs, xs.index(3), xs.count(1))
    print(xs[:2], xs[1:3])
    xs.insert(0, 9)
    print(xs)
    xs.extend([4, 5])
    print(xs)
    xs.remove(4)
    print(xs)
    print(xs.pop(), xs)
    xs.reverse()
    print(xs)
    print(xs.copy() == xs, xs + [1], list(xs), [*xs], xs * 2)
    del xs[1]
    print(xs)
    xs.clear()
    print(xs)
    dictionaries_and_sets()


main()
