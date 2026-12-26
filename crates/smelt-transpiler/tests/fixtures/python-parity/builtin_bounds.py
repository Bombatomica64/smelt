from typing import Any, TypeVar

I = TypeVar("I", bound=int)


def add1[N: int](n: N) -> int:
    return n + 1


def keep[N: int](n: N) -> N:
    if n > 3:
        print("big", n)
    return n


def half[N: float](n: N) -> float:
    return n / 2


def shout[S: str](s: S) -> S:
    print(s.upper(), len(s), s + "!")
    return s


def best(xs: list[I]) -> I:
    top = xs[0]
    for x in xs:
        if x > top:
            top = x
    return top


def never[N: int](n: N) -> N:
    print(n * 2, -n, abs(n), f"{n}")
    return n


class Tally[N: float]:
    def __init__(self, start: N) -> None:
        self.start = start
        self.seen: list[N] = []

    def add(self, n: N) -> float:
        self.seen.append(n)
        return self.start + sum(x * 2 for x in self.seen)


print(add1(3), add1(True))
print(keep(True), keep(7), keep(False) is False)
print(half(3), half(2.5))
print(shout("ab"))
print(best([3, 9, 4]), best([False, True]))
t = Tally(1.0)
print(t.add(2.0), t.add(3.5), t.start)
u = Tally(0.5)
print(u.add(1.25))


a: Any = 5
b: Any = True
c: Any = "hey"
print(add1(a), add1(b), keep(a), keep(b), shout(c), half(a))
try:
    add1(c)
except TypeError:
    print("no int")


def shifted[N: float](a: N) -> float:
    return a + 0.5


def tried(value: int) -> str:
    try:
        return str(shifted(value))
    except OverflowError as error:
        return f"OverflowError {error}"


print(shifted(1), shifted(1.25), tried(2), tried(10**400))
