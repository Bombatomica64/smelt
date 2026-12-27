from typing import Any, Protocol, Self, SupportsAbs, TypeVar
from collections.abc import Hashable, Sized


class Ordered(Protocol):
    def __lt__(self, other: Any, /) -> bool: ...


class Addable(Protocol):
    def __add__(self, other: Self, /) -> Self: ...


class Ver:
    def __init__(self, major: int) -> None:
        self.major = major

    def __lt__(self, other: "Ver") -> bool:
        print("lt", self.major, other.major)
        return self.major < other.major


class Loud(Ver):
    def __lt__(self, other: Ver) -> bool:
        print("loud")
        return self.major > other.major


class Picky:
    def __init__(self, n: int) -> None:
        self.n = n

    def __lt__(self, other: "Picky") -> bool:
        if self.n < 0:
            raise ValueError("negative")
        return self.n < other.n

    def __len__(self) -> int:
        return self.n

    def __abs__(self) -> float:
        return self.n + 0.5

    def __add__(self, other: "Picky") -> "Picky":
        return Picky(self.n + other.n)


def small[T: Ordered](a: T, b: T) -> T:
    return a if a < b else b


def below[T: Ordered](a: T, b: T) -> bool:
    return b > a


def least[T: Ordered](xs: list[T]) -> T:
    best = xs[0]
    for x in xs[1:]:
        if x < best:
            best = x
    return best


def unused[T: Ordered](a: T, b: T) -> T:
    return b if b < a else a


def size[S: Sized](s: S) -> int:
    return len(s)


def longer[S: Sized](a: S, b: S) -> S:
    return a if len(a) >= len(b) else b


def reach[A: SupportsAbs[float]](a: A) -> float:
    return abs(a) + 1


def twice[T: Addable](a: T) -> T:
    return a + a


def grow[T: Addable](a: T, b: T) -> T:
    a += b
    return a


H = TypeVar("H", bound=Hashable)


def count(xs: list[H]) -> dict[H, int]:
    out: dict[H, int] = {}
    for x in xs:
        out[x] = out.get(x, 0) + 1
    return out


print(small(2, 1), small("b", "a"), small(2.5, 1.5), small(True, False))
print(small(Ver(3), Ver(2)).major, small(Loud(3), Loud(2)).major)
v: Ver = Loud(5)
print(small(v, Ver(1)).major)
print(below(Ver(1), Ver(2)), below(1, 2))
nan = float("nan")
print(small(nan, 1.0), below(nan, 1.0), below(1.0, nan))
print(least([3, 1, 2]), least([[2, 1], [1, 9], [1]]), least([(2, "a"), (1, "b")]))
print(least([Ver(3), Ver(2)]).major)
try:
    small(Picky(-1), Picky(2))
except ValueError as e:
    print("bad", e)
print(size("héé"), size([1, 2]), size({1: 2}), size((1, 2, 3)), size(Picky(4)), size({1}))
print(longer("ab", "c"), longer([1], [2, 3]))
print(reach(-2.5), reach(Picky(2)))
print(twice(2), twice("ab"), twice([1]), twice(Picky(4)).n)
xs = [1]
ys = grow(xs, [2])
print(xs, ys is xs, grow(1, 2), grow("a", "b"))
print(count([1, 2, 1]), count(["a", "a"]), count([1.5, 1.5]))


def same(x: int | str, y: int | str) -> None:
    try:
        print(small(x, y))
    except TypeError as e:
        print("no order:", e)


same(1, 2)
same(1, "a")
same("a", 1)
