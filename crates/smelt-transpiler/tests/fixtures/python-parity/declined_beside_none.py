from typing import Any


class Money:
    def __init__(self, cents: int) -> None:
        self.cents = cents

    def __add__(self, other: object) -> "Money | None":
        if other == 0:
            return None
        if not isinstance(other, Money):
            return NotImplemented
        return Money(self.cents + other.cents)


total = Money(1) + 0
print(total is None)
try:
    print(Money(1) + "a")
except TypeError as error:
    print(error)


class Loose:
    def __add__(self, other: object) -> Any:
        return None if other == 0 else NotImplemented


print(Loose() + 0)
try:
    print(Loose() + 1)
except TypeError as error:
    print(error)


class Log:
    def __init__(self) -> None:
        self.seen: list[int] = []

    def __lshift__(self, other: object) -> None:
        if isinstance(other, int):
            self.seen.append(other)
            return None
        return NotImplemented


log = Log()
print(log << 3, log.seen)
try:
    print(log << "a")
except TypeError as error:
    print(error)


class Scaled:
    def __init__(self, held: Any) -> None:
        self.held = held

    def __mul__(self, other: object) -> Any:
        return self.held if isinstance(other, int) else NotImplemented


print(Scaled("x") * 1, Scaled(None) * 1)
try:
    print(Scaled(3) * 1.5)
except TypeError as error:
    print(error)
