"""Members of a bounded value in functions that keep it in a set, and of protocols that properties fill."""

from typing import Protocol


class Named(Protocol):
    hits: int

    @property
    def name(self) -> str: ...

    def rename(self, to: str) -> str: ...


class Dog:
    def __init__(self, name: str) -> None:
        self._name = name
        self.hits = 0

    @property
    def name(self) -> str:
        if not self._name:
            raise ValueError("no name")
        return "dog " + self._name

    def rename(self, to: str) -> str:
        old = self._name
        self._name = to
        return old


class Cat:
    def __init__(self, name: str) -> None:
        self.name = name
        self.hits = 10

    def rename(self, to: str) -> str:
        old = self.name
        self.name = to
        return old


def names[A: Named](xs: list[A]) -> list[str]:
    seen: set[A] = set()
    found: list[str] = []
    for x in xs:
        if x not in seen:
            seen.add(x)
            x.hits += 1
            found.append(x.name + "/" + x.rename("r"))
    return found


def hit[A: Named](a: A) -> A:
    a.hits += 1
    return a


def safe_name[A: Named](a: A) -> str:
    try:
        return a.name
    except ValueError as error:
        return str(error)


d = Dog("d")
c = Cat("c")
print(names([d, d, Dog("e")]), names([c, c]))
print(d.hits, c.hits, d.name, c.name)
print(hit(d) is d, hit(c).hits, d.hits)
print(safe_name(d), safe_name(c), safe_name(Dog("")))

class Scorer(Protocol):
    def score(self, n: int) -> int: ...


class Up:
    def score(self, n: int) -> int:
        return n + 1


class Never:
    def score(self, n: int) -> int:
        raise ValueError(f"no score for {n}")


def best[S: Scorer](ss: list[S], n: int) -> S | None:
    found: S | None = None
    for s in ss:
        if found is None or s.score(n) > found.score(n):
            found = s
    return found


b = best([Up(), Up()], 1)
print(b is not None and b.score(2))
try:
    best([Never(), Never()], 3)
except ValueError as error:
    print(error)
