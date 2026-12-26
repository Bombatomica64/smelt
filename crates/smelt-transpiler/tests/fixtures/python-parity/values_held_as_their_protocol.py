"""A value of a type parameter in a slot of the protocol that bounds it: what is
written through the protocol is written to the object."""

from typing import Protocol


class Named(Protocol):
    @property
    def name(self) -> str: ...

    def shout(self, times: int) -> str: ...


class Dog:
    def __init__(self, name: str) -> None:
        self._name = name
        self.calls = 0

    @property
    def name(self) -> str:
        return self._name

    def shout(self, times: int) -> str:
        self.calls += 1
        return self._name * times


class Cat:
    def __init__(self) -> None:
        self.name = "cat"

    def shout(self, times: int) -> str:
        return "meow" * times


class Owner:
    def __init__(self, base: Named) -> None:
        self.base = base

    def meet(self, other: Named) -> str:
        return self.base.shout(1) + other.shout(2)


def loud(n: Named) -> str:
    return n.shout(2)


def many(*all: Named) -> str:
    return ",".join(n.name for n in all)


def owns[A: Named](a: A) -> tuple[A, Owner]:
    o = Owner(a)
    print(loud(a), o.meet(a), many(a, a))
    o.base = a
    return a, o


def spread[A: Named](*items: A) -> str:
    return many(*items) + many(items[0])


def rename[A: Dog](a: A) -> A:
    change(a)
    return a


def change(d: Dog) -> None:
    d._name = d._name + "!"
    if d.calls > 100:
        raise ValueError(d.name)


def fails[A: Dog](a: A) -> str:
    a.calls = 200
    try:
        change(a)
    except ValueError as error:
        return f"failed {error}"
    return "fine"


d, o = owns(Dog("rex"))
print(d.calls, o.base.name)
c, _ = owns(Cat())
print(c.name)
print(spread(Dog("a"), Dog("b")), spread(Cat()))
print(rename(d).name, d.name, fails(d), d.name)


class Counted(Protocol):
    name: str
    count: int


class Hound:
    def __init__(self, name: str) -> None:
        self.name = name
        self.count = 0
        self.tags: list[str] = []


class Lynx:
    def __init__(self, name: str) -> None:
        self.name = name
        self.count = 5


KEPT: list[Counted] = []


def relabel(n: Counted) -> None:
    n.name = n.name + "!"
    n.count += 1


def keep(n: Counted) -> Counted:
    KEPT.append(n)
    return n


def through[A: Counted](a: A) -> A:
    relabel(a)
    keep(a)
    a.name = "[" + a.name + "]"
    return a


hound = through(Hound("rex"))
print(hound.name, hound.count, KEPT[0].name, KEPT[0] is hound, hound.tags)
KEPT[0].name = "kept"
print(hound.name)
lynx = through(Lynx("tom"))
print(lynx.name, lynx.count, KEPT[1].name)
relabel(lynx)
print(lynx.name, KEPT[1] is lynx, keep(lynx) is lynx)
