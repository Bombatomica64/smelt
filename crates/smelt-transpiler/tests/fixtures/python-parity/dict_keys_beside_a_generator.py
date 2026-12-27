from collections.abc import Iterator


# dk4
def f(xs: dict[int, str]) -> int:
    return sum(xs)


def g(xs: Iterator[int]) -> int:
    return sum(xs)


print(f({4: "x"}), g((n for n in [2, 1])))
