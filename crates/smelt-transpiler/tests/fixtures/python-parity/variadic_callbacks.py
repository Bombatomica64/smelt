from typing import Callable


def apply_all(value: int, *steps: Callable[[int], int]) -> int:
    for step in steps:
        value = step(value)
    return value


print(apply_all(3, lambda n: n + 4, lambda n: n * 2))
print(apply_all(8))
