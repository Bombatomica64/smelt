from dataclasses import dataclass


class C:
    def __init__(self) -> None:
        self.limit = 1


class D:
    limit = 2


@dataclass
class E:
    limit: float
    name: str = "e"

    def grow(self) -> None:
        self.limit += 0.5


def raise_limit(v: C | D) -> None:
    v.limit = v.limit + 10


def double(v: C | D) -> None:
    v.limit *= 2


def reset(v: C | E) -> None:
    v.limit = 0


calls: list[str] = []


def pick(v: C | D) -> C | D:
    calls.append("receiver")
    return v


def value() -> int:
    calls.append("value")
    return 77


c, d, e = C(), D(), E(1.5)
raise_limit(c)
raise_limit(d)
print(c.limit, d.limit, D.limit, D().limit)
double(c)
double(d)
print(c.limit, d.limit, D.limit)
D.limit = 5
print(d.limit, D().limit)
pick(c).limit = value()
pick(d).limit = value()
print(c.limit, d.limit, calls)
reset(c)
reset(e)
print(c.limit, e.limit == 0, e.name)
mixed: list[C | D] = [C(), D(), c]
for item in mixed:
    item.limit += 1
print([item.limit for item in mixed], c.limit)
