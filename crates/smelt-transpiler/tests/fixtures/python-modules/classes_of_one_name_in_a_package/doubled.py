from collections.abc import Callable


class Times:
    def __init__(self, n: int) -> None:
        self.n = n

    def __call__(self, f: Callable[[int], int]) -> Callable[[int], int]:
        def inner(x: int) -> int:
            return f(x) * self.n

        return inner


@Times(2)
def inc(x: int) -> int:
    return x + 1
