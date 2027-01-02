"""A list that a generic body makes finds the same `nan`, which is not equal to itself."""


def same[T](left: T, right: T) -> bool:
    return left == right


def alone[T](value: T, other: T) -> tuple[bool, bool]:
    made = [other]
    return value in made, [value] == made


nan = float("nan")
print(same(nan, nan), alone(nan, nan), alone(nan, 1.5), alone(1.5, 1.5))
