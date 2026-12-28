from typing import Callable

def add(a: int, b: int = 10) -> int:
    return a + b

plus = add

def one(a: int) -> int:
    return a * 100

def show(f: Callable[[int, int], int], xs: list[int]) -> str:
    try:
        return str(f(*xs))
    except TypeError as e:
        return str(e)

def local(xs: list[int]) -> str:
    g = add
    h: Callable[[int, int], int] = add
    try:
        return str(g(*xs)) + " " + str(h(*xs))
    except TypeError as e:
        return str(e)

for xs in [[1], [1, 2], [1, 2, 3], []]:
    try:
        print(plus(*xs))
    except TypeError as e:
        print(e)
    print(show(add, xs), show(lambda p, q: p * q, xs), show(plus, xs))
    print(local(xs))

def times(a: int, b: int = 3) -> int:
    return a * b

def rebound(xs: list[int], other: bool) -> int:
    # A name bound twice is no alias of the first function.
    f = add
    if other:
        f = times
    return f(*xs)

print(rebound([4], False), rebound([4], True), rebound([4, 5], True))
