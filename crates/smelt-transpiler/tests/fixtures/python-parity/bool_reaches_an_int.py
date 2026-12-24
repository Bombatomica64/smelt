from typing import TypeVar

T = TypeVar("T")


def keep(v: T, seen: list[T]) -> None:
    seen.append(v)


def pick(a: T, b: T) -> T:
    return b


def flags() -> tuple[bool, bool]:
    return (True, False)


def twice(n: int) -> int:
    if n > 1:
        return n > 5
    return n


def show(v: T) -> None:
    if isinstance(v, int):
        n: int = v
        print(n, n + 1, type(n).__name__)


def default(n: int = True) -> int:
    return n


class Point:
    def __init__(self, n: int = False) -> None:
        self.n: int = n


def main() -> None:
    xs: list[int] = []
    keep(True, xs)
    keep(2, xs)
    print(xs, pick(1, True), pick(True, 1))
    b = 3 > 2
    ys: list[int] = [n > 1 for n in [1, 2]]
    print(ys, [b, 1])
    pair: tuple[int, int] = flags()
    print(pair)
    print(twice(7), twice(1), default(), default(True))
    x: int = 5 if b else b
    x = b
    print(x)
    x += 1
    print(x)
    y: int = b if b else 3
    print(y)
    show(True)
    show(4)
    p = Point()
    print(p.n)
    q = Point(True)
    print(q.n)
    d: dict[str, int] = {}
    d["a"] = b
    print(d, d.get("a", True), d.get("z", True), d.setdefault("k", False))
    g: dict[int, int] = {n: n > 1 for n in [1, 2]}
    print(g)
    nested: list[list[int]] = [[True], [0, False]]
    print(nested)
    a, c = 1, 2
    a = c > 1
    print(a)
    print(int(b), +b, -b, int(x), f"{x:d}", f"{b:d}")
    t: tuple[int, str] = (b, "s")
    print(t)
    print(xs)
    xs.extend([True])
    print(xs, True in xs, xs.count(True), xs.index(True))
    print(list(range(b, 3)))
    print("ab"[b], "ab" * b, [1, 2][b])


main()
