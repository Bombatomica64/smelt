"""`format` of an object asks its class's `__format__`, also where no static type
says the class."""

from typing import Any


class Noisy:
    def __format__(self, spec: str) -> str:
        return "f" + spec


class Price:
    def __init__(self, amount: float) -> None:
        self.amount = amount

    def __str__(self) -> str:
        return "a price"

    def __format__(self, spec: str) -> str:
        if not spec:
            return str(self)
        return format(self.amount, spec) + " EUR"


class Sale(Price):
    pass


class Named:
    def __str__(self) -> str:
        return "named"


class Refuses:
    def __format__(self, spec: str) -> str:
        raise ValueError("no format " + spec)


def shown(value: object) -> str:
    return f"{value:>6}|{value}"


def shown_any[T](value: T) -> str:
    return f"{value}"


print(f"{Noisy():>3}", f"{Noisy()}", format(Noisy()), format(Noisy(), "abc"))
print(f"{Price(2.5):.2f}", f"{Price(2.5)}", "{:.1f} {}".format(Price(3.25), Price(1)), f"{Sale(4):.0f}")
print(shown(Noisy()), shown(5), shown("ab"), shown(2.5))
width = 4
dynamic: Any = Price(7)
print(f"{dynamic:{width}.1f}", f"{dynamic!s:>9}", f"{Price(1.5):{width}.2f}", format(dynamic, ".3f"))
print(shown_any(Noisy()), shown_any(3), shown_any(Named()), shown_any([1, 2]), shown_any(None))
spec = "05d"
print(format(42, spec), format(True), format(3.0), format("x"), format([1]), format(None), format("x", ">4"))
maybe: Price | None = Price(9)
if shown_any(0) == "1":
    maybe = None
print(f"{maybe}")
for value in [Refuses(), Named()]:
    try:
        print(shown(value))
    except (TypeError, ValueError) as error:
        print(type(error).__name__, error)
print("%s" % Price(1), str(Price(1)), [f"{item:x}" for item in [Noisy(), 255]])
