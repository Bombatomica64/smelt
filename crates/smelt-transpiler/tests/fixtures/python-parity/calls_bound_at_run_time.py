# Calls whose argument count only the run tells, and the errors they raise.
from typing import Callable


def f(a: int, b: int, c: int = 3, *, k: int = 0, key: int = 1) -> str:
    return f"{a} {b} {c} {k} {key}"


def g(a: int, /, b: int, *, k: int, j: int) -> str:
    return f"{a} {b} {k} {j}"


def v(a: int, *r: int, k: int, **kw: int) -> str:
    return f"{a} {r} {k} {kw}"


def show(run: Callable[[], str]) -> None:
    try:
        print(run())
    except TypeError as e:
        print("TypeError:", e)


class K:
    def __init__(self, a: int, b: int = 2) -> None:
        self.t = f"{a} {b}"

    def m(self, a: int, b: int = 3) -> str:
        return f"{a} {b}"


rows: list[list[int]] = [[], [1], [1, 2], [1, 2, 3], [1, 2, 3, 4]]
for xs in rows:
    show(lambda: f(*xs))
    show(lambda: f(*xs, k=5))
    show(lambda: g(*xs, k=1, j=2))
    show(lambda: v(*xs, k=2))
    show(lambda: f(0, *xs))
    show(lambda: K(1).m(*xs))
    show(lambda: K(*xs).t)
ds: list[dict[str, int]] = [
    {},
    {"a": 1, "b": 2},
    {"a": 1, "b": 2, "ky": 3},
    {"a": 1, "k": 2, "j": 1},
    {"b": 1, "k": 2, "j": 1},
    {"zzzzz": 1},
    {"b": 2},
]
for d in ds:
    show(lambda: f(**d))
    show(lambda: f(1, **d))
    show(lambda: g(1, **d))
    show(lambda: v(1, **d))
    show(lambda: v(**d))
    show(lambda: f(1, b=2, **d))
    show(lambda: v(*[1, 2], x=2, **d, **{"q": 1}))
    show(lambda: K(**d).t)
    show(lambda: K(1).m(**d))


def outer(d: dict[str, int]) -> str:
    def inner(a: int, b: int = 5) -> str:
        return f"{a} {b}"

    return inner(**d)


show(lambda: outer({"b": 1}))
show(lambda: outer({"a": 1}))
show(lambda: outer({"c": 1}))


def pos(a: int, b: int = 2, *args: int, c: int = 0) -> str:
    return f"{a} {b} {args} {c}"


xs = [1, 2, 3]
print(pos(*xs, c=1))
print(pos(*xs, 9, *xs, c=2))
print(pos(0, *xs))
print(pos(*[7]))


def forward(*a: int, **k: int) -> str:
    return target(*a, **k)


def target(a: int, b: int = 2, *r: int, z: int = 0) -> str:
    return f"{a} {b} {r} {z}"


print(forward(1), forward(1, 5, 6, z=3))
