from collections.abc import Callable


class Scale:
    def twice[N: (int, float)](self, n: N, times: int = 2) -> N:
        return n * times


def twice[N: (int, float)](n: N, times: int = 2) -> N:
    return n * times


def both[T](f: Callable[[T], T], x: T) -> T:
    return f(x)


def all_of(f: Callable[[int], int], xs: list[int]) -> int:
    return f(*xs)


def tries(f: Callable[[int], int]) -> None:
    print(all_of(f, [4]), all_of(f, [4, 5]))
    try:
        all_of(f, [1, 2, 3])
    except TypeError as error:
        print(error)


# A copy for each type, called with as many arguments as the run tells.
print(both(twice, 3), both(twice, 1.5))
tries(twice)
scale = Scale()
print(both(scale.twice, 3), both(scale.twice, 1.5))
tries(scale.twice)
