"""Arguments run left to right as written, whatever parameter each one binds."""

def t(n: int) -> int:
    print("t", n)
    return n


def s(n: str) -> list[str]:
    print("s", n)
    return [n]


class P:
    def m(self, a: int, b: int, c: list[str], d: int = 7) -> int:
        print(a, b, c, d)
        return a


def p() -> P:
    print("p")
    return P()


def f(a: int, b: int = 5, *, c: int = 6) -> int:
    print(a, b, c)
    return a


p().m(t(1), d=t(4), c=s("x"), b=t(2))
f(b=t(2), a=t(1))
f(c=t(3), b=f(b=t(9), a=t(8)), a=t(1))
k = 4
f(b=t(2), a=k)


def inner(z: int) -> None:
    f(b=t(z), a=t(z + 1))
    while f(b=t(0), a=0) > 0:
        pass
    xs = [f(c=t(n), a=t(n)) for n in range(2)]
    print(xs, f(b=t(1), a=t(2)) and f(b=t(3), a=t(4)))


inner(5)


def made() -> list[int]:
    print("made")
    return []


class Kept:
    def m(self, a: int, xs: list[int] = made(), n: int = len("abc")) -> None:
        xs.append(a)
        print(xs, n)


print("start")
Kept().m(1)
Kept().m(a=2)
Kept().m(n=1, a=3)
Kept().m(4, xs=[])


# An argument is read when its turn comes: what a later one changes does not
# reach it, and what an earlier one changed does.
turn = 1


def bump() -> int:
    global turn
    turn += 10
    return turn


def show_turns(a: int, b: int, c: int = 0) -> None:
    print(a, b, c)


class Tally:
    def __init__(self, count: int) -> None:
        self.count = count

    def up(self) -> int:
        self.count += 1
        return self.count

    def show(self, a: int, b: int) -> None:
        print(a, b)


def grow(xs: list[int]) -> int:
    xs.append(9)
    return len(xs)


def show_list(size: int, xs: list[int]) -> None:
    print(size, xs)


show_turns(b=turn, a=bump())
show_turns(b=bump(), a=turn)
show_turns(c=turn, b=bump(), a=turn)
tally = Tally(1)
tally.show(b=tally.count, a=tally.up())
tally.show(b=tally.up(), a=tally.count)
growing = [1]
show_list(xs=growing, size=grow(growing))
