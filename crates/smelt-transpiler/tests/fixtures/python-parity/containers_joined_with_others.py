from enum import IntEnum


class Level(IntEnum):
    LOW = 1


def total(values: list[float]) -> float:
    return sum(values)


def joined(xs: list[float], ys: list[int], levels: list[Level]) -> list[float]:
    kept: list[float] = xs + ys
    kept += ys
    print(len(kept), sum(xs + ys), total(xs + ys), max(ys + xs), sorted(ys + xs)[0] + 1)
    print(levels + ys, ys + levels, 2 in ys + levels)
    for value in xs + ys:
        print(value * 2)
    print(
        {1.5} & {2},
        {1.5, 2.0} & {2},
        {1.5, 2.0} - {2},
        {2} <= {1.5, 2.0},
        {1, 2} == {1.0, 2.0},
    )
    return xs + ys


print(len(joined([2.5], [3], [Level.LOW])))


def flags(
    ones: list[bool],
    ys: list[int],
    names: list[tuple[str, float]],
    more: list[tuple[str, int]],
) -> None:
    print(
        ones + ys,
        ys + ones,
        names + more,
        {True} | {2},
        sorted({2} | {Level.LOW}),
        ones == ys,
    )
    print([1.5] + [2], [True] + [2], [1] + [Level.LOW], [Level.LOW] + [1.5])


flags([True], [1], [("a", 1.5)], [("b", 1)])


def answered(xs: list[float], ys: list[int]) -> list[float]:
    held: list[float] = []
    held = xs + ys
    print(len(held), xs + ys == ys + xs, (xs + ys) * 2, (xs + ys)[1], 3 in xs + ys)
    held.extend(xs + ys)
    return ys + xs


print(sum(answered([2.5], [3])))
