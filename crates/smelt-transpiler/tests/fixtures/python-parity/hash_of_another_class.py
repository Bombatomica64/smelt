class Base:
    def __init__(self, n: int) -> None:
        self.n = n

    def __eq__(self, other: object) -> bool:
        return isinstance(other, Base) and other.n == self.n

    def __hash__(self) -> int:
        return self.n + 100


class Kept(Base):
    __hash__ = Base.__hash__

    def __eq__(self, other: object) -> bool:
        return isinstance(other, Kept) and other.n == self.n


class ByIdentity:
    __hash__ = object.__hash__

    def __init__(self, n: int) -> None:
        self.n = n

    def __eq__(self, other: object) -> bool:
        return isinstance(other, ByIdentity) and other.n == self.n


class Closed:
    __hash__ = None  # type: ignore[assignment]

    def __init__(self, n: int) -> None:
        self.n = n


def tries(value: object) -> str:
    try:
        return str(len({value}))
    except TypeError as error:
        return "unhashable " + str("Closed" in str(error))


k = Kept(1)
print(hash(k), k in {Kept(1)}, {k: "a"}[Kept(1)], len({k, Kept(1), Kept(2)}))
i = ByIdentity(1)
print(i in {i}, i == ByIdentity(1), len({i, ByIdentity(1)}))
print(tries(k), tries(i), tries(Closed(1)))
