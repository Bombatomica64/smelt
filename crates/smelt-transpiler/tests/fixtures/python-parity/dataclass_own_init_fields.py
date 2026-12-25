"""`eq`, `repr` and unset fields of a dataclass that writes its `__init__`."""

from dataclasses import dataclass, field


# An `__init__` that leaves a field unset.
@dataclass
class Partial:
    a: int
    b: str = "b"
    c: list[int] = field(default_factory=list)

    def __init__(self, a: int) -> None:
        self.a = a

    def __post_init__(self) -> None:
        print("never called")


p = Partial(1)
print(p.a, p.b)
try:
    print(p.c)
except AttributeError as error:
    print("AttributeError:", error)
try:
    print(p)
except AttributeError as error:
    print("AttributeError:", error)
try:
    print(p == Partial(1))
except AttributeError as error:
    print("AttributeError:", error)
p.c = [3]
print(p)


# `eq` and `repr` are over the fields, whatever `__init__` takes.
@dataclass
class Point:
    x: int
    y: int = 0

    def __init__(self, text: str) -> None:
        parts = text.split(",")
        self.x = int(parts[0])
        self.y = int(parts[1])
        self.source = text


print(
    Point("1,2"),
    Point("1,2") == Point("1, 2"),
    Point("1,2") == Point("1,3"),
    Point("1,2").source,
)
points = [Point("1,2"), Point("3,4")]
print(points, Point("3,4") in points, points.index(Point("3,4")))


@dataclass(eq=False)
class Same:
    x: int

    def __init__(self, x: int) -> None:
        self.x = x + 1


one = Same(1)
print(one, one == Same(1), one == one)


@dataclass(repr=False)
class Quiet:
    x: int = field(default=3)

    def __init__(self) -> None:
        self.x = 4

    def __repr__(self) -> str:
        return f"quiet {self.x}"


print(Quiet(), Quiet() == Quiet())


# Frozen, ordered and hashed dataclasses, and a method that calls another.
@dataclass
class Account:
    limit = 10
    owner: str
    balance: int = 0

    def __init__(self, owner: str, deposits: list[int], bonus: int = 0) -> None:
        self.owner = owner
        self.balance = self.total(deposits) + bonus
        if self.balance > self.limit:
            raise ValueError(f"{owner} over {self.limit}")

    def total(self, deposits: list[int]) -> int:
        return sum(deposits)


class Doubled(Account):
    limit = 100

    def total(self, deposits: list[int]) -> int:
        return 2 * sum(deposits)


print(Account("a", [1, 2]), Doubled("d", [1, 2], bonus=5))
try:
    Account("a", [9, 9])
except ValueError as error:
    print(error)
print(Doubled("d", [9, 9]), Account("a", []) == Account("a", []))
