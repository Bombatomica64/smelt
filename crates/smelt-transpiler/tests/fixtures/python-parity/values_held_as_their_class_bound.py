"""A value of a type parameter in a slot of its bound: one object, seen as the class."""

from typing import Protocol


class Base:
    def __init__(self, name: str) -> None:
        self.name = name
        self.seen = 0

    def hello(self) -> str:
        return f"base {self.name}"


class Sub(Base):
    def hello(self) -> str:
        return f"sub {self.name}"


class Deep(Sub):
    def __init__(self, name: str) -> None:
        super().__init__(name)
        self.extra = [1]


class Named(Protocol):
    name: str

    def hello(self) -> str: ...


class Other:
    def __init__(self) -> None:
        self.name = "other"

    def hello(self) -> str:
        return "other says"


REGISTRY: list[Base] = []


def takes_base(b: Base) -> str:
    b.seen += 1
    return b.hello()


def takes_named(n: Named) -> str:
    return n.hello() + "!"


def takes_maybe(b: Base | None = None) -> str:
    return "none" if b is None else b.hello()


def takes_either(b: Base | int) -> str:
    return str(b) if isinstance(b, int) else b.hello()


def passes[A: Base](a: A) -> A:
    print(takes_base(a), takes_maybe(a), takes_either(a), takes_base(b=a))
    return a


def passes_sub[A: Sub](a: A) -> A:
    print(takes_base(a))
    return a


def passes_named[A: Named](a: A) -> A:
    print(takes_named(a), a.name)
    return a


def base_to_named[A: Base](a: A) -> str:
    return takes_named(a)


def registers[A: Base](a: A) -> A:
    REGISTRY.append(a)
    return a


def returns_base[A: Base](a: A) -> Base:
    return a


def lists[A: Base](a: A, b: A) -> list[Base]:
    held: list[Base] = [a, b]
    held.append(a)
    first: Base = b
    held.append(first)
    return held


def keyed[A: Base](a: A) -> dict[str, Base]:
    return {a.name: a}


class Shelf:
    def __init__(self) -> None:
        self.top: Base | None = None

    def put[A: Base](self, a: A) -> A:
        self.top = a
        return a


class Box[A: Base]:
    def __init__(self, item: A) -> None:
        self.item = item

    def show(self) -> str:
        return takes_base(self.item)


def picks[A: Base](items: list[A]) -> str:
    out = ""
    for item in items:
        out += takes_base(item) + ";"
    return out


def in_closure[A: Base](a: A) -> str:
    def inner() -> str:
        return takes_base(a)

    return inner() + (lambda x: takes_base(x))(a)


s = passes(Sub("s"))
print(s.seen, s.hello())
b = passes(Base("b"))
print(b.seen)
d = passes_sub(Deep("d"))
print(d.extra, d.seen)
o = passes_named(Other())
passes_named(s)
print(base_to_named(d))
print(registers(d) is d, REGISTRY[0] is d, REGISTRY[0].hello())
print(isinstance(REGISTRY[0], Deep), type(REGISTRY[0]).__name__)
print(returns_base(d).hello(), returns_base(d) is d)
l = lists(d, d)
print(len(l), l[0] is l[2], [x.hello() for x in l])
print({k: v.hello() for k, v in keyed(s).items()})
shelf = Shelf()
print(shelf.put(d).extra, shelf.top is d)
print(Box(d).show(), Box(b).show(), d.seen)
print(picks([d, d]), picks([s]), in_closure(d))


class Shape:
    def __init__(self, sides: int) -> None:
        self.sides = sides


class Square(Shape):
    def __init__(self, width: int) -> None:
        super().__init__(4)
        self.width = width


def first(shape: Shape, other: Shape) -> Shape:
    return shape if shape.sides > other.sides else other


def larger[S: Shape](a: S, b: S) -> int:
    found = first(a, b)
    return found.width if isinstance(found, Square) else found.sides


print(larger(Square(7), Square(2)), larger(Shape(5), Shape(6)))
