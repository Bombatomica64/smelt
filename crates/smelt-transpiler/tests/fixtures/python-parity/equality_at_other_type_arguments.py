"""`==` of instances of one generic class at type arguments that differ."""

from dataclasses import dataclass


@dataclass
class Pair[A, B]:
    left: A
    right: B


class Box[T]:
    def __init__(self, n: T) -> None:
        self.n = n

    def __eq__(self, other: object) -> bool:
        if not isinstance(other, Box):
            return NotImplemented
        return self.n == other.n


class Tall[T](Box[T]):
    pass


class Plain[T]:
    def __init__(self, n: T) -> None:
        self.n = n


def same(a: object, b: object) -> bool:
    return a == b


print(
    Pair(1, "a") == Pair(1.0, "a"),
    Pair(1, 2) == Pair("a", 2),
    Pair(1, 2) != Pair(1, 2.0),
)
print(Box(1) == Box(1.0), Box(1) == Box("a"), Box(1) != Box(True), Box(1) == 1)
print(Box(1) == Tall(1.0), Tall("a") == Box("a"), Tall(1) == Tall("x"))
print(Plain(1) == Plain("a"), Plain(1) != Plain(1.0))
print(
    same(Box(1), Box(1.0)),
    same(Box(1), Box("a")),
    same(Pair(1, 2), Pair(1.0, 2)),
    same(Tall(1), Box(1.0)),
)
many: list[object] = [Box(1), Box("a"), Pair(1, 2)]
print(
    Box(1.0) in many,
    Box("b") in many,
    many.index(Box("a")),
    many == [Box(1.0), Box("a"), Pair(1, 2.0)],
)


class Base[T]:
    def __init__(self, n: T) -> None:
        self.n = n

    def __eq__(self, other: object) -> bool:
        print("base")
        if isinstance(other, Base):
            return self.n == other.n
        return NotImplemented


class Low[T](Base[T]):
    def __eq__(self, other: object) -> bool:
        print("low")
        if isinstance(other, Low):
            return self.n == other.n
        return NotImplemented


one = Base("a")
two = Low(1)
three = Low(2.5)
print(one == two, two == one, two == three, three == two, one != two)
print(two == "x", one == Base(3))
pairs = [(Base(1), Base("a")), (Base(2), Base("b"))]
print([left == right for left, right in pairs])
