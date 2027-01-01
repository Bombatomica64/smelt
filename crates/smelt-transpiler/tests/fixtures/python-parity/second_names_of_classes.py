from dataclasses import dataclass
from enum import Enum
from typing import Generic, TypeVar
T = TypeVar("T")
class Base:
    count: int = 0
    def __init__(self, v: int) -> None:
        self.v = v
    @classmethod
    def make(cls) -> "Base":
        return cls(9)
    def who(self) -> str:
        return "base"
B = Base
class Sub(B):
    def who(self) -> str:
        return "sub" + super().who()
class Box(Generic[T]):
    def __init__(self, item: T) -> None:
        self.item = item
Bx = Box
class Color(Enum):
    RED = 1
C = Color
Err = ValueError
class Mine(Exception):
    pass
M = Mine
Num = int
Chain = B
class K:
    S = 3
Base2 = Base
def shadow(B: int) -> int:
    return B + 1
def quoted(x: "Chain") -> "B":
    return x
def main() -> None:
    B.count += 1
    print(Base.count, B(1).v, B.make().v, Sub(2).who(), isinstance(Sub(1), B), B.__name__)
    print(Bx(3).item, Bx("a").item, C.RED, C(1), [c.name for c in C])
    try:
        raise Err("x")
    except Err as e:
        print(type(e).__name__, e)
    try:
        raise M("y")
    except (M, Err) as e:
        print(type(e).__name__, e)
    print(Num("4") + 1, isinstance(3, Num), Chain(5).v, shadow(3), K.S, quoted(Chain(6)).v)
    b: Bx[int] = Bx(4)
    print(b.item)
main()


@dataclass(frozen=True)
class Key:
    v: int


Name = Key


def add(seen: set[Name], listed: list[Name], by_text: dict[str, Name]) -> Name:
    seen.add(Key(0))
    seen.add(Name(0))
    listed.append(Key(1))
    by_text["a"] = Name(2)
    return listed[0]


def stored() -> None:
    seen: set[Name] = set()
    listed: list[Name] = []
    by_text: dict[str, Key] = {}
    print(add(seen, listed, by_text), seen, listed, by_text, isinstance(listed[0], Name))


stored()


def scopes(items: list[int]) -> None:
    # A name that a scope binds again is its own there, and the class's around it.
    print([Num for Num in items], (lambda B: B + 1)(4), B(7).v)
    Base = 5
    print(Base, B(8).v)


class Holder:
    Num = 2

    def read(self) -> int:
        return Num("3")


scopes([1, 2])
print(Holder().read(), Holder.Num)
