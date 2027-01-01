"""Two lists with the same `nan` are equal, where a generic body compares only values."""


def same[T](left: T, right: T) -> bool:
    return left == right


nan = float("nan")
print(same(nan, nan), same([nan], [nan]), same((1, nan), (1, nan)), same([1.5], [2.5]))
