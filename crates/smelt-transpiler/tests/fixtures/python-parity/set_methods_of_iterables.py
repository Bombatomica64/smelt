from typing import Any


def sets(a: Any, xs: list[int], words: tuple[str, ...]) -> None:
    s = {1, 2, 3}
    s.update([4, 5], (6,), range(8, 10))
    print(
        sorted(s),
        sorted(s.union(xs, {40})),
        s.intersection([1, 2], (2, 3)),
        sorted(s.difference([1], {2})),
    )
    print(sorted(s.symmetric_difference([1, 99])))
    s.difference_update(xs, [4])
    print(
        sorted(s),
        s.isdisjoint([77]),
        s.issubset(range(10)),
        s.issuperset([5]),
        sorted(s.union()),
        s.intersection() == s,
    )
    s.intersection_update([5, 6, 7], {5, 6})
    s.symmetric_difference_update([6, 8])
    s.update()
    s.update([])
    print(sorted(s), len(s.union(a)), sorted(s.union(n * 2 for n in xs)))
    names: set[str] = set()
    names.update(words, "ab", {"k": 1})
    print(
        sorted(names), sorted(names.difference("ab")), sorted(names.union(["z"], "y"))
    )
    d: set[Any] = {1.0, 3}
    d.intersection_update([1])
    print(
        d,
        {1.0, 7.5}.intersection([1]),
        sorted({2.5}.union([1])),
        {2.5, 1.0}.difference([1]),
        {2.5}.isdisjoint([1]),
    )
    d.update([5, 6], {"x"}, a)
    print(len(d), 5 in d, "x" in d)
    kept: set[float] = {2.5}.union([1])
    kept.update([3])
    print(len(kept), sum(kept))


sets([1, 2, 1], [1, 2], ("q", "r"))
sets({"k": 1}, [3], ())
