class ValueError(Exception):
    pass


def len(x: list[int]) -> int:
    return 99


def f(a: int, b: int = 7) -> int:
    return a + b


def g(*parts: int, k: int = 1) -> str:
    return f"{parts} {k}"


xs = [1, 2]
ys = [5]
kw = {"b": 3}
print(f(*xs), f(*ys), f(*ys, **kw), g(*xs, k=4), len(xs))
a, b = xs
first, *rest = xs
print(a, b, first, rest)
try:
    raise ValueError("mine")
except ValueError as error:
    print("got", error)


def run(xs: list[int]) -> str:
    len = 5
    list = 6
    a, *mid, z = xs
    p, q, r = xs
    return "{} {} {}".format(*xs) + f" {a} {mid} {z} {p} {q} {r} {len} {list}"


print(run([1, 2, 3]))


def pair(xs: list[int]) -> str:
    try:
        a, b = xs
        return f"{a} {b}"
    except Exception as error:
        return f"{type(error).__name__} {error}"


print(pair([1, 2]), pair([1]), pair([1, 2, 3]))
*init, x, y = [1, 2, 3, 4]
*none, u, v = (8, 9)
print(init, x, y, none, u, v)
