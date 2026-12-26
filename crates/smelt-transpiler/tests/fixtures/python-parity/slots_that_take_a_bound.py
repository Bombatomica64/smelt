"""Each place a value of a type parameter enters as its bound."""

from collections.abc import Iterator
from dataclasses import dataclass, field


@dataclass
class Base:
    name: str

    def hello(self) -> str:
        return f"base {self.name}"


@dataclass
class Sub(Base):
    size: int = 3

    def hello(self) -> str:
        return f"sub {self.name}"


@dataclass
class Holder:
    one: Base
    more: list[Base] = field(default_factory=list)


def either[A: Base](a: A, own: bool) -> Base:
    if own:
        return a
    return Base("made")


def picked[A: Base](a: A, flag: bool) -> Base:
    got: Base = a if flag else Base("other")
    return got


def held[A: Base](a: A) -> Holder:
    h = Holder(a, [a])
    h.one = a
    h.more.append(a)
    h.more.insert(0, a)
    h.more[0] = a
    h.more.extend([a, a])
    return h


def keyed[A: Base](a: A) -> dict[str, Base]:
    out: dict[str, Base] = {a.name: a}
    out["x"] = a
    out.setdefault("y", a)
    out.update({"z": a})
    return out


def paired[A: Base](a: A) -> tuple[Base, int]:
    return a, 1


def tupled[A: Base](a: A) -> list[Base]:
    return [a, a]


def maybe[A: Base](a: A | None) -> str:
    def show(b: Base | None) -> str:
        return "-" if b is None else b.hello()

    return show(a) + (show(a) if a is not None else "none")


def sized[A: Base](a: A) -> int:
    if isinstance(a, Sub):
        return a.size
    return 0


def yields[A: Base](a: A) -> Iterator[Base]:
    b: Base = a
    yield b
    yield Base("y")


def comp[A: Base](xs: list[A]) -> list[Base]:
    return [x for x in xs]


def sequence[A: Base](xs: list[A]) -> list[Base]:
    return list(xs)


def equal[A: Base](a: A, b: Base) -> bool:
    return a == b


def is_same[A: Base](a: A, b: Base) -> bool:
    return a is b


s = Sub("s")
b = Base("b")
for v in (either(s, True), either(s, False), either(b, True), picked(s, True), picked(s, False)):
    print(v.hello(), type(v).__name__, v is s)
h = held(s)
print(h.one is s, [x.hello() for x in h.more], h.more[0] is s)
print({k: v is s for k, v in keyed(s).items()})
print(paired(s)[0].hello(), paired(s)[0] is s, [x is s for x in tupled(s)])
print(maybe(s), maybe(None), sized(s), sized(b))
print([y.hello() for y in yields(s)])
print([x is s for x in comp([s, s])], [x.hello() for x in sequence([s])])
print(equal(s, s), equal(b, Base("b")), equal(b, s), is_same(s, s), is_same(b, s))
