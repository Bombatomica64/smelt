"""Fields and properties written through a bound."""


class Base:
    def __init__(self, name: str) -> None:
        self.name = name
        self.hits = 0
        self.tags: list[str] = []
        self._level = 1

    @property
    def level(self) -> int:
        return self._level

    @level.setter
    def level(self, value: int) -> None:
        if value < 0:
            raise ValueError(f"no level {value}")
        self._level = value


class Loud(Base):
    @property
    def level(self) -> int:
        return self._level * 10

    @level.setter
    def level(self, value: int) -> None:
        print("set", value)
        self._level = value


class Other:
    def __init__(self) -> None:
        self.hits = 40


def touch[A: Base](a: A, tag: str) -> A:
    a.hits += 1
    a.name = tag + a.name
    a.tags.append(tag)
    a.tags = a.tags + [tag]
    return a


def raise_level[A: Base](a: A, by: int) -> int:
    a.level += by
    return a.level


def guarded[A: Base](a: A, to: int) -> str:
    try:
        a.level = to
    except ValueError as error:
        return str(error)
    return "ok"


def swap[A: Base, B: Base](a: A, b: B) -> None:
    a.name, b.name = b.name, a.name


class Cage[A: Base]:
    def __init__(self, held: A) -> None:
        self.held = held

    def poke(self) -> int:
        self.held.hits += 10
        held = self.held
        held.level = 7
        return held.hits


def never[A: Base](a: A) -> None:
    a.hits = 0


def later[A: Base](a: A) -> A:
    def bump() -> None:
        a.hits += 5

    bump()
    bump()
    return a


b = Base("b")
s = Loud("s")
alias = s
print(touch(b, "x").name, touch(s, "y").tags, alias.hits, alias.name, touch(s, "z") is alias)
print(raise_level(b, 2), raise_level(s, 2), b.level, s.level)
print(guarded(b, -1), guarded(b, 3), guarded(s, -1), b.level)
swap(b, s)
print(b.name, s.name)
print(Cage(s).poke(), alias.hits, alias.level, Cage(b).poke(), b.level)
print(later(b).hits, later(s) is s, s.hits)
