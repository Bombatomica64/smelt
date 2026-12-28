"""`NotImplemented`, the answer of a method for an operand it does not take."""

from typing import Any


class Meters:
    def __init__(self, v: float) -> None:
        self.v = v

    def __add__(self, o: object) -> "Meters":
        if not isinstance(o, Meters):
            return NotImplemented
        return Meters(self.v + o.v)

    def __lt__(self, o: object) -> bool:
        if not isinstance(o, Meters):
            return NotImplemented
        return self.v < o.v

    def __le__(self, o: "Meters") -> bool:
        return self.v <= o.v


class Feet:
    def __init__(self, v: float) -> None:
        self.v = v

    def __radd__(self, o: object) -> Meters:
        if isinstance(o, Meters):
            return Meters(o.v + self.v * 0.3)
        return NotImplemented

    def __gt__(self, o: object) -> bool:
        if isinstance(o, Meters):
            return self.v * 0.3 > o.v
        return NotImplemented


def orders() -> None:
    a, b = Meters(1.0), Feet(10.0)
    print((a + b).v, (a + a).v)
    print(a < b, a < Meters(2.0), a > Meters(0.5), a <= a)
    try:
        print(a < 3)
    except TypeError as e:
        print(e)
    try:
        a + 1
    except TypeError as e:
        print(e)
    xs = [Meters(3.0), Meters(1.0), Meters(2.0)]
    print([x.v for x in sorted(xs)], min(xs).v, max(xs).v)
    r = a.__add__(b)
    print(r is NotImplemented)
    s = a.__add__(a)
    if s is not NotImplemented:
        print(s.v)


class Cm:
    def __init__(self, v: float) -> None:
        self.v = v

    def __add__(self, o: "Cm") -> "Cm":
        if not isinstance(o, Cm):
            return NotImplemented
        return Cm(self.v + o.v)

    def __lt__(self, o: "Cm") -> bool:
        if not isinstance(o, Cm):
            return NotImplemented
        return self.v < o.v


class Inch:
    def __init__(self, v: float) -> None:
        self.v = v

    def __radd__(self, o: Cm) -> Cm:
        return Cm(o.v + 2.5 * self.v)

    def __gt__(self, o: Cm) -> bool:
        return self.v * 2.5 > o.v


class Sub(Cm):
    def __add__(self, o: Cm) -> "Sub":
        r = super().__add__(o)
        if r is NotImplemented:
            return NotImplemented
        return Sub(r.v + 1)


class Tag(str):
    pass


def total(xs: list[Cm]) -> Cm:
    r = xs[0]
    for x in xs[1:]:
        r += x
    return r


def add(x: Cm, y: Cm | int | str) -> str:
    try:
        return str((x + y).v)  # ty: ignore
    except TypeError as e:
        return str(e)


def units() -> None:
    a, b = Cm(1.0), Inch(2.0)
    print((a + b).v, a < b, a < a)
    print((Sub(1) + a).v, (a + Sub(1)).v, total([a, Sub(2), a]).v)
    print(type(Sub(1) + a).__name__)
    print(add(a, a), add(a, 3), add(Sub(1), "x"))
    x = 1
    x -= 0.5
    print(x)


class V:
    def __init__(self, n: int) -> None:
        self.n = n

    def __add__(self, other: object) -> "V":
        if isinstance(other, V):
            return V(self.n + other.n)
        return NotImplemented

    def __mul__(self, k: int) -> "V":
        return V(self.n * k)

    def __rmul__(self, k: int) -> "V":
        return V(self.n * k)

    def __iadd__(self, other: "V") -> "V":
        self.n += other.n
        return self


def plain() -> None:
    v = V(2)
    print((v + V(3)).n)
    print((v * 3).n, (4 * v).n)
    w = v
    v += V(10)
    print(w.n)


class VCalled:
    def __init__(self, n: int) -> None:
        self.n = n

    def __add__(self, o: object) -> "VCalled":
        if isinstance(o, VCalled):
            return VCalled(self.n + o.n)
        return NotImplemented

    def __radd__(self, o: object) -> "VCalled":
        return self.__add__(o)

    def twice(self) -> "VCalled":
        return self.__add__(self)


def called() -> None:
    v = VCalled(2)
    print(v.__add__(VCalled(3)).n, v.twice().n)
    w = v.__add__(v)
    print(w.n)
    try:
        print(5 + v)
    except TypeError as e:
        print(e)


class Kg:
    def __init__(self, n: int) -> None:
        self.n = n

    def __add__(self, o: object) -> "Kg":
        if isinstance(o, Kg):
            return Kg(self.n + o.n)
        return NotImplemented

    def __sub__(self, o: "Kg") -> "Kg":
        if not isinstance(o, Kg):
            return NotImplemented
        if o.n > self.n:
            raise ValueError("less than nothing")
        return Kg(self.n - o.n)

    def __lt__(self, o: object) -> bool:
        if isinstance(o, Kg):
            return self.n < o.n
        return NotImplemented

    def __repr__(self) -> str:
        return f"{self.n}kg"


class Load:
    def __radd__(self, o: object) -> str:
        return f"loaded {o}"

    def __gt__(self, o: object) -> bool:
        return True


def added(a: Any, b: Any) -> Any:
    return a + b


def taken(a: Any, b: Any) -> Any:
    return a - b


def below(a: Any, b: Any) -> Any:
    return a < b


def of_any_values() -> None:
    two = Kg(2)
    print(
        added(two, Kg(3)),
        added(two, Load()),
        taken(two, Kg(1)),
        below(two, Kg(3)),
        below(two, Load()),
    )
    for ask in (added, taken, below):
        try:
            print(ask(two, 3))
        except TypeError as error:
            print(error)
    try:
        taken(two, Kg(5))
    except ValueError as error:
        print(error)


orders()
units()
plain()
called()
of_any_values()
