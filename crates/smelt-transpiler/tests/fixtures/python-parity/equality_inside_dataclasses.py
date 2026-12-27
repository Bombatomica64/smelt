from dataclasses import dataclass


class Temp:
    def __init__(self, c: float) -> None:
        self.c = c

    def __eq__(self, other: object) -> bool:
        if isinstance(other, Temp):
            return self.c == other.c
        if isinstance(other, (int, float)):
            return self.c == other
        return NotImplemented


@dataclass
class Reading:
    at: str
    temp: Temp
    tags: list[Temp]


@dataclass
class Late(Reading):
    pass


a = Reading("x", Temp(1.0), [Temp(2.0)])
b = Reading("x", Temp(1.0), [Temp(2.0)])
c = Reading("x", Temp(1.0), [Temp(3.0)])
print(a == b, a == c, a in [c, b], [a, c].index(b), a == Late("x", Temp(1.0), [Temp(2.0)]))
print(Temp(1.0) == 1, 1.0 == Temp(1.0), Temp(1.0) == "x", Temp(2.0) != 2)
pair: tuple[Temp, str] = (Temp(1.0), "k")
print(pair == (Temp(1.0), "k"), Temp(1.0) in (Temp(0.0), Temp(1.0)))
by: dict[str, Temp] = {"a": Temp(1.0)}
print(by == {"a": Temp(1.0)}, Temp(1.0) in by.values(), by.get("a") == Temp(1.0), by.get("b") == Temp(1.0))
maybes: list[Temp | None] = [None, Temp(1.0)]
print(Temp(1.0) in maybes, None in maybes, maybes.count(Temp(1.0)), maybes == [None, Temp(1.0)])
same = [t for t in [Temp(1.0), Temp(2.0)] if t == Temp(2.0)]
print(len(same), max([Temp(1.0), Temp(3.0)], key=lambda t: t.c) == Temp(3.0))


def equal[T](left: T, right: T) -> bool:
    return left == right


print(equal(Temp(1.0), Temp(1.0)), equal(Temp(1.0), Temp(2.0)))
