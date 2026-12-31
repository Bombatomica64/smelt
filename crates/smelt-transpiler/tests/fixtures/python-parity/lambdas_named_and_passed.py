# Unannotated lambdas read elsewhere than where they are called.
from collections.abc import Callable
from functools import reduce

twice = lambda n: n * 2
limit = 10
capped = lambda n: min(n, limit)
second = lambda pair: pair[1]


def apply(given: Callable[[int], int], to: int) -> int:
    return given(to)


def uses(limit: int) -> None:
    print(twice(4), twice("ab"), apply(twice, 5), limit)
    print(sorted([(1, "b"), (2, "a")], key=second))


def shadowed() -> None:
    wider = lambda n: n + 100
    print(wider(1), apply(wider, 1))
    base = 3
    more = lambda n: n + base
    print(list(map(more, [1, 2])), [more(n) for n in range(2)])
    lazy = map(more, [1, 2])
    base = 30
    print(sum(more(n) for n in range(2)), list(lazy), sum(map(more, [1])))
    join = lambda a, b: f"{a}-{b}"
    print(reduce(join, ["a", "b", "c"]))


def bounded() -> None:
    print(capped(20), capped(3))


uses(1)
shadowed()
bounded()
print(sorted([(1, "b"), (2, "a")], key=second), apply(twice, 2))
