import functools
import itertools
from enum import IntEnum


class Level(IntEnum):
    LOW = 1
    HIGH = 2


def names(xs: list[int]) -> list[str]:
    return [type(x).__name__ for x in xs]


def spread(**kw: int) -> list[str]:
    return [type(x).__name__ for x in kw.values()]


def rest(*args: int) -> list[str]:
    return [type(x).__name__ for x in args]


def added(a: int, b: int) -> int:
    return a + b


def times(a: int, b: int) -> int:
    return a * b


count: int = 0


def bump(n: int) -> None:
    global count
    count += n


def main(n: int) -> None:
    xs: list[int] = [n, 1, 5]
    print(
        isinstance(n, Level),
        names(xs),
        functools.reduce(added, xs),
        functools.reduce(times, xs, 1),
        list(itertools.accumulate(xs)),
    )
    for i, x in enumerate(xs, n):
        print(i, x)
    del xs[n]
    xs.insert(n, 9)
    print(
        xs.pop(n),
        xs * n,
        list(range(n, 5)),
        list(itertools.islice(xs, n)),
        list(itertools.chain(xs, [1])),
        xs[-n:],
    )
    xs *= n
    other = {"a": n, "b": 4}
    plain = {"c": 4}
    print(
        spread(**other),
        spread(**plain, d=3),
        rest(*xs),
        rest(1, n),
        rest(*[1, 2]),
        {**other, **plain},
    )
    bump(n)
    print(
        count,
        isinstance(count, Level),
        "%d|%5d|%x" % (n, n, n),
        "{:>4}|{}".format(n, n),
        str(n) + "!",
        int(n) + 1,
        float(n),
    )
    t = (n, "a")
    a, b = t
    print(
        a,
        b,
        isinstance(a, Level),
        t[0] + 1,
        n if n > 1 else 7,
        (lambda v: v + 1)(n),
        [n, 2].index(n),
        divmod(7, n),
        hash(n) == hash(2),
    )
    try:
        print([1, 2][n])
    except IndexError as error:
        print("IndexError", error)
    grid: list[list[int]] = [[0] * n for _ in range(n)]
    grid[1][0] = n
    print(
        grid,
        sum(x for row in grid for x in row),
        max(row[0] for row in grid),
        isinstance(grid[1][0], Level),
    )


main(Level.HIGH)
main(2)
