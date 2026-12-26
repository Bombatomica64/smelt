"""Fields, properties, class variables and inherited members read through a bound."""

from typing import ClassVar, Generic, TypeVar


class Base:
    kind: ClassVar[str] = "base"

    def __init__(self, name: str) -> None:
        self.name = name
        self.hits = 0

    @property
    def title(self) -> str:
        return self.name.upper()

    def me(self) -> "Base":
        return self

    def __len__(self) -> int:
        return len(self.name)

    def __lt__(self, other: "Base") -> bool:
        return self.name < other.name


class Sub(Base):
    kind: ClassVar[str] = "sub"

    @property
    def title(self) -> str:
        return "sub " + self.name

    def me(self) -> "Sub":
        return self


def describe[A: Base](a: A) -> str:
    return a.kind + ":" + a.title + ":" + str(a.hits)


def touch[A: Base](a: A) -> A:
    a.hits += 1
    a.name = a.name + "!"
    return a


def base_of[A: Base](a: A) -> Base:
    return a.me()


def as_base[A: Base](a: A) -> Base:
    return a


def takes_base(b: Base) -> str:
    return b.title


def passes[A: Base](a: A) -> str:
    return takes_base(a)


def size[A: Base](a: A) -> int:
    return len(a)


def least[A: Base](a: A, b: A) -> A:
    return a if a < b else b


class Cage[A: Base]:
    def __init__(self, held: A) -> None:
        self.held = held

    def label(self) -> str:
        return self.held.title

    def put(self, other: A) -> A:
        old = self.held
        self.held = other
        return old


B = TypeVar("B", bound=Base)


class Old(Generic[B]):
    def __init__(self, held: B) -> None:
        self.held = held

    def name(self) -> str:
        return self.held.name


b = Base("bee")
s = Sub("ess")
print(describe(b), describe(s))
print(touch(b).name, touch(s).name, b.hits, s.hits)
print(touch(s) is s)
print(base_of(s).title, as_base(s).title, passes(s), passes(b))
print(size(b), size(s))
print(least(b, s).name, least(Sub("a"), Sub("b")).title)
cage = Cage(s)
print(cage.label(), cage.put(Sub("new")).name, cage.label())
wide: Cage[Base] = Cage(b)
print(wide.label(), wide.put(s).name, wide.label())
print(Old(s).name(), Old(b).name())
