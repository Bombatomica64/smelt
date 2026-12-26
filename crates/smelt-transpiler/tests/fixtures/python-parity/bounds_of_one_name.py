from typing import Any, Protocol


class Ordered(Protocol):
    def __lt__(self, other: Any, /) -> bool: ...


class Named(Protocol):
    def name(self) -> str: ...


class Dog:
    def __init__(self, n: str, age: int) -> None:
        self.n = n
        self.age = age

    def name(self) -> str:
        return self.n

    def __lt__(self, other: "Dog") -> bool:
        return self.age < other.age


class Tree:
    def __init__(self, h: int) -> None:
        self.h = h

    def height(self) -> int:
        return self.h


class Shelf[A: Named]:
    def __init__(self, a: A) -> None:
        self.a = a

    def tag(self) -> str:
        return self.a.name() + "."


class Wood[A: Tree]:
    def __init__(self, a: A) -> None:
        self.a = a

    def tag(self) -> str:
        return str(self.a.height() + 1)


class Rack[A: Ordered]:
    def __init__(self, a: A) -> None:
        self.a = a
        self.all: list[A] = [a]

    def put(self, a: A) -> A:
        self.all.append(a)
        if a < self.a:
            self.a = a
        return self.a


def older[D: Dog](a: D, b: D) -> D:
    return b if a < b else a


def pick[T: Ordered](a: T, b: T) -> T:
    return a if a < b else b


def any_pick(a: Any, b: Any) -> None:
    try:
        print("picked", pick(a, b))
    except TypeError as e:
        print("no:", e)


print(Shelf(Dog("rex", 3)).tag(), Wood(Tree(4)).tag())
r = Rack(5)
print(r.put(7), r.put(2), r.a)
q = Rack(Dog("a", 4))
print(q.put(Dog("b", 2)).name(), q.a.name())
print(older(Dog("a", 1), Dog("b", 2)).name())
any_pick(1, 2.5)
any_pick(1, "a")
any_pick(None, 1)
any_pick([1, "a"], [1, 2])
nan = float("nan")
any_pick(nan, 1.0)
