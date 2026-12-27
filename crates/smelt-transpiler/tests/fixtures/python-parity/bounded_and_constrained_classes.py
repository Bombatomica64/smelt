from abc import ABC, abstractmethod
from typing import Callable, Generic, Iterable, Mapping, Protocol, Sequence, TypeVar


# bc1
class AnBc1:
    def __init__(self, n: str) -> None:
        self.name = n
        self.fed = 0

    def say(self) -> str:
        return self.name

    def feed(self, n: int) -> int:
        if n < 0:
            raise ValueError("negative")
        self.fed += n
        return self.fed


class DogBc1(AnBc1):
    def say(self) -> str:
        return "woof " + self.name

    def bark(self) -> str:
        return self.name + "!"


class Named(Protocol):
    def nm(self) -> str: ...


class U:
    def __init__(self) -> None:
        self.k = 4

    def nm(self) -> str:
        return "u"


class CageBc1[A: AnBc1]:
    def __init__(self, a: A) -> None:
        self.a = a
        self.items: list[A] = [a]

    def nm(self) -> str:
        return self.a.say() + "/" + self.a.name

    def add(self, x: A) -> None:
        self.items.append(x)

    def names(self) -> list[str]:
        return [x.say() for x in self.items]

    def feed_all(self, n: int) -> int:
        return sum((x.feed(n) for x in self.items))

    def longest(self) -> A:
        best = self.items[0]
        for x in self.items:
            if len(x.name) > len(best.name):
                best = x
        return best


class Shower:
    def show[N: Named](self, n: N) -> N:
        print(n.nm())
        return n

    def rename[A: AnBc1](self, a: A, to: str) -> A:
        a.name = to
        return a


c = CageBc1(DogBc1("d"))
print(c.nm(), c.a.bark())
c.add(DogBc1("longer"))
print(c.names(), c.longest().bark(), c.feed_all(2))
try:
    c.feed_all(-1)
except ValueError as e:
    print("bad", e)
p = CageBc1(AnBc1("p"))
print(p.nm(), p.names())
s_bc1 = Shower()
print(s_bc1.show(U()).k, s_bc1.rename(DogBc1("x"), "y").bark())


# bc2
class AnBc2:
    def __init__(self, n: str) -> None:
        self.name = n

    def say(self) -> str:
        return self.name


class DogBc2(AnBc2):
    def say(self) -> str:
        return "woof " + self.name


class CageBc2[A: AnBc2]:
    def __init__(self, a: A) -> None:
        self.a = a

    def noise(self) -> str:
        return self.a.say()

    def twice(self) -> str:
        return self.noise() + self.noise()

    def swap(self, other: "CageBc2[A]") -> A:
        old = self.a
        self.a = other.a
        other.a = old
        return self.a


class KennelBc2(CageBc2[DogBc2]):
    def size(self) -> int:
        return len(self.twice())


class Adder:
    def __init__(self) -> None:
        self.total = 0

    def add(self, xs: Sequence[int], by: int = 1) -> int:
        for x in xs:
            self.total += x * by
        return self.total

    def both(self) -> int:
        return self.add([1, 2]) + self.add((3, 4), by=2)


def loud_bc2[A: AnBc2](c: CageBc2[A]) -> str:
    return c.twice().upper()


def make() -> CageBc2[DogBc2]:
    print("made")
    return CageBc2(DogBc2("m"))


a = CageBc2(DogBc2("a"))
b = CageBc2(DogBc2("b"))
print(a.twice(), a.swap(b).say(), b.noise())
print(loud_bc2(a), loud_bc2(CageBc2(AnBc2("q"))))
k_bc2 = KennelBc2(DogBc2("k"))
print(k_bc2.size(), k_bc2.twice())
print(make().noise())
ad = Adder()
print(ad.both(), ad.add(range(3)), ad.add(xs=(5, 6)))
print([x.noise() for x in [a, b]])


# bc4
class AnBc4:
    def __init__(self, n: str) -> None:
        self.name = n

    def say(self) -> str:
        return self.name


class DogBc4(AnBc4):
    def say(self) -> str:
        return "woof " + self.name


class CageBc4[A: AnBc4]:
    def __init__(self, a: A) -> None:
        self.a = a

    def twice(self) -> str:
        return self.a.say() + self.a.say()


class KennelBc4(CageBc4[DogBc4]):
    def size(self) -> int:
        return len(self.twice())


def loud_bc4[A: AnBc4](c: CageBc4[A]) -> str:
    return c.twice().upper()


print(loud_bc4(CageBc4(DogBc4("a"))))
k_bc4 = KennelBc4(DogBc4("k"))
print(k_bc4.twice())
print(k_bc4.size())


# bm1
class Entity:
    def __init__(self, key: int) -> None:
        self.key = key

    def label(self) -> str:
        return f"entity {self.key}"


class User(Entity):
    def __init__(self, key: int, name: str) -> None:
        super().__init__(key)
        self.name = name

    def label(self) -> str:
        return f"user {self.name}"


E = TypeVar("E", bound=Entity)


class Repo(Generic[E]):
    def __init__(self) -> None:
        self.rows: dict[int, E] = {}

    def save(self, row: E) -> E:
        self.rows[row.key] = row
        return row

    def save_all(self, rows: Iterable[E]) -> int:
        for row in rows:
            self.save(row)
        return len(self.rows)

    def find(self, key: int) -> E | None:
        return self.rows.get(key)

    def labels(self) -> list[str]:
        return [row.label() for row in self.rows.values()]

    def each(self, f: Callable[[E], str]) -> list[str]:
        return [f(row) for row in self.rows.values()]


class Service:
    def __init__(self, repo: Repo[User]) -> None:
        self.repo = repo

    def register(self, names: Iterable[str]) -> list[str]:
        for i, name in enumerate(names):
            self.repo.save(User(i, name))
        return self.repo.labels()


class Counter:
    def __init__(self) -> None:
        self.seen: dict[str, int] = {}

    def merge(self, other: Mapping[str, int]) -> "Counter":
        for k, v in other.items():
            self.seen[k] = self.seen.get(k, 0) + v
        return self


repo: Repo[User] = Repo()
service = Service(repo)
print(service.register(("ann", "bob")), service.register(["cyd"]))
print(repo.save_all([User(7, "dee")]), repo.save_all((User(8, "eli"), User(9, "fay"))))
found = repo.find(7)
print(found.name if found is not None else None, repo.find(70) is None)
print(repo.each(lambda u: u.name.upper()))
plain: Repo[Entity] = Repo()
plain.save(User(1, "gus"))
plain.save(Entity(2))
print(plain.labels())
print(Counter().merge({"a": 1}).merge({"a": 2, "b": 5}).seen)


# bm2
class Num[N: (int, float)]:
    def __init__(self, v: N) -> None:
        self.v = v

    @property
    def raw(self) -> N:
        return self.v

    def plus(self, n: N) -> "Num[N]":
        return Num(self.v + n)

    def chain(self, ns: Sequence[N]) -> "Num[N]":
        out: Num[N] = self
        for n in ns:
            out = out.plus(n)
        return out

    @staticmethod
    def tag() -> str:
        return "num"


print(Num(2).plus(3).plus(4).raw, Num(1.5).plus(0.25).raw)
print(Num(2).chain([1, 2]).v, Num(0.5).chain((1.5, 2.5)).v)
print(Num.tag(), Num(1).tag())


# bm3
class Stats:
    def mean(self, xs: Sequence[float]) -> float:
        return sum(xs) / len(xs)

    def spread(self, xs: Sequence[float]) -> float:
        m = self.mean(xs)
        return max((abs(x - m) for x in xs))


class Loud(Stats):
    def mean(self, xs: Sequence[float]) -> float:
        print("mean of", len(xs))
        return super().mean(xs)


s_bm3 = Stats()
print(s_bm3.spread([1.0, 2.0, 6.0]))
q = Loud()
print(q.mean([1.0, 3.0]), q.spread([2.0, 4.0]))
f = s_bm3.mean
print(f([4.0, 6.0]))
