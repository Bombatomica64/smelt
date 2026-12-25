from typing import Protocol


class HasSize(Protocol):
    size: int


class Base:
    size: int

    def __init__(self) -> None:
        self.size = 3


class Given(Base):
    @property
    def size(self) -> int:
        return 77

    @size.setter
    def size(self, value: int) -> None:
        print("set", value)


def ask(thing: HasSize) -> int:
    thing.size = 4
    return thing.size + 1


base: Base = Given()
print(ask(Base()), ask(Given()), ask(base))
print(base.size)


def choose(pick: Base | None, either: Base | str) -> int:
    kept = pick.size if pick is not None else 0
    return kept + (0 if isinstance(either, str) else either.size)


print(choose(Given(), Given()), choose(Base(), "x"), choose(None, base))
print([b.size for b in [Base(), Given()]], sum(b.size for b in [Base(), base]))
