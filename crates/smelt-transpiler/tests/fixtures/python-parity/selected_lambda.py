from typing import Callable


def double(x: int) -> int:
    return x * 2


def select(enabled: bool) -> Callable[[int], int] | None:
    print("select", enabled)
    return double if enabled else None


def argument() -> int:
    print("argument")
    return 3


def run(enabled: bool, step: int) -> int:
    return (select(enabled) or (lambda x: x + step))(argument())


def choose(flag: bool, n: int) -> int:
    return ((lambda x: x + 1) if flag else (lambda x: x - 1))(n)


def combine(x: int, y: int, callback=None) -> int:
    return (callback or (lambda a, b: a + b))(x, y)


def multiply(a: int, b: int) -> int:
    return a * b


print(run(False, 10), run(True, 10))
print(choose(True, 4), choose(False, 4))
print(combine(2, 3), combine(2, 3, multiply))
