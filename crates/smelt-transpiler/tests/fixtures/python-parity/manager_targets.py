class CM:
    def __init__(self, n: int, end: bool = False) -> None:
        self.n = n
        self.end = end

    def __enter__(self) -> int:
        return self.n

    def __exit__(self, *a: object) -> bool:
        return self.end


class Held:
    x: int = 0


def f(flag: bool) -> int | str:
    x: int | str = "none"
    if flag:
        with CM(4) as x:
            pass
    return x


print(f(True), f(False))
h = Held()
items = [0, 0]
with CM(5) as h.x, CM(6) as items[1]:
    print(h.x, items)
print(h.x, items)
y = 1
for i in range(3):
    with CM(i, True) as y:
        if i == 2:
            raise ValueError
print(y)
named = {"a": 1}


class Refusing:
    @property
    def x(self) -> int:
        return 0

    @x.setter
    def x(self, value: int) -> None:
        raise ValueError(value)


refusing = Refusing()
try:
    with CM(9) as refusing.x:
        print("never")
except ValueError as e:
    print("out", e)
with CM(9, True) as refusing.x:
    print("never")
with CM(8) as named["b"]:
    print(named)
print("after")


class Pair:
    def __enter__(self) -> tuple[int, int]:
        return (1, 2)

    def __exit__(self, kind: type | None, value: Exception | None, tb: object) -> None:
        print("out", value is None)


class Me:
    n = 0

    def __enter__(self) -> "Me":
        self.n += 1
        return self

    def __exit__(self, *a: object) -> None:
        self.n -= 1


with Pair() as (a, b):
    print(a, b)
with (Pair(), Pair()):
    print("two")
me = Me()
with me as one, me as two:
    print(one.n, two is me)
print(me.n)


def pick(o: Me | None) -> int:
    if o is None:
        return -1
    with o:
        total = o.n
    return total


def of_each(m: Pair | Me) -> None:
    with m as v:
        print(isinstance(v, Me))


print(pick(me), pick(None))
of_each(me)
of_each(Pair())
