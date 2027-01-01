"""A container finds the same `nan` in a generic body, which is not equal to itself."""


def same[T](left: T, right: T) -> bool:
    return left == right


def among[T](value: T, values: list[T]) -> bool:
    return value in values


def equal_lists[T](left: list[T], right: list[T]) -> bool:
    return left == right


nan = float("nan")
print(same(nan, nan), among(nan, [nan]), equal_lists([nan], [nan]))
mixed: list[int | float] = [1, 2.0]
whole: int | float = 1.0
print(among(whole, mixed), same(mixed[1], 2), same(1.5, 1.5))
