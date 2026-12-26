from pkg.base import total


def both(a: set[int]) -> int:
    return total(a) + total((1, 2))
