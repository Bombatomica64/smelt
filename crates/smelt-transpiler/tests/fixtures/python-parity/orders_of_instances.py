from typing import Protocol, Self


# lt1
class BLt1:
    def __init__(self, n: int) -> None:
        self.n = n

    def __lt__(self, o: "BLt1") -> bool:
        print("lt", self.n, o.n)
        return self.n < o.n


class C(BLt1):
    def __gt__(self, o: "BLt1") -> bool:
        print("gt", self.n, o.n)
        return self.n > o.n


class V:
    def __init__(self, n: int) -> None:
        self.n = n

    def __le__(self, o: int) -> bool:
        return self.n <= o

    def __ge__(self, o: int) -> bool:
        return self.n >= o


print(BLt1(1) < C(2), C(5) > BLt1(3), C(1) < BLt1(4))
print(V(1) <= 2, V(3) >= 4)


# lt2
class Ordered(Protocol):
    def __lt__(self, other: Self, /) -> bool: ...


class Ver:
    def __init__(self, major: int, minor: int = 0) -> None:
        self.major = major
        self.minor = minor

    def __lt__(self, other: "Ver") -> bool:
        return (self.major, self.minor) < (other.major, other.minor)


class Box[T]:
    def __init__(self, v: T) -> None:
        self.v = v


def smallest[T: Ordered](xs: list[T]) -> T:
    best = xs[0]
    for x in xs[1:]:
        if x < best:
            best = x
    return best


print(
    smallest([3, 1, 2]),
    smallest(["b", "a"]),
    smallest([Ver(2), Ver(1, 5), Ver(1, 7)]).minor,
)
a = Ver(1)
b = Ver(2)
if a < b and (not b < a):
    print("older")


# bound method
class BBoundMethod:
    def __init__(self, n: int) -> None:
        self.n = n

    def __lt__(self, o: "BBoundMethod") -> bool:
        return self.n < o.n


def least[X: BBoundMethod](a: X, b: X) -> X:
    return a if a < b else b


print(least(BBoundMethod(3), BBoundMethod(2)).n)
