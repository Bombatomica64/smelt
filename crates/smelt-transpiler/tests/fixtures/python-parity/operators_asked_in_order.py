"""Which of two operands an operator asks, and what `x += y` binds."""


class A:
    def __init__(self, n: int) -> None:
        self.n = n

    def __add__(self, o: "A") -> "A":
        print("A.add")
        return A(self.n + o.n)

    def __radd__(self, o: "A") -> "A":
        print("A.radd")
        return A(o.n + self.n)


class B(A):
    def __radd__(self, o: A) -> "B":
        print("B.radd")
        return B(o.n - self.n)


class C(A):
    pass


class D(B):
    def __add__(self, o: A) -> "D":
        print("D.add")
        return D(self.n * o.n)


def add(x: A, y: A) -> int:
    z = x + y
    return z.n


def classes_below() -> None:
    all_of: list[A] = [A(5), B(3), C(2), D(4)]
    for x in all_of:
        for y in all_of:
            print(type(x).__name__, type(y).__name__, add(x, y))
    r = A(1) + B(2)
    print(r.n, type(r).__name__)
    q = B(1) + D(2)
    print(q.n, type(q).__name__)


class Base:
    def __init__(self, n: int) -> None:
        self.n = n

    def __add__(self, other: "Base") -> "Base":
        return Base(self.n + other.n)

    def __sub__(self, other: "Base") -> int:
        return self.n - other.n

    def __rsub__(self, other: "Base") -> int:
        return 0


class Middle(Base):
    def __rsub__(self, other: Base) -> int:
        return 100


def own_reflected() -> None:
    a = Base(5)
    b = Middle(2)
    print((a + b).n, a - b, b - a, a - a)


class Acc:
    def __init__(self) -> None:
        self.items: list[int] = []

    def __iadd__(self, o: int) -> "Acc":
        self.items.append(o)
        return self

    def __ior__(self, o: list[int]) -> "Acc":
        self.items.extend(o)
        return self

    def __isub__(self, o: object) -> "Acc":
        if isinstance(o, int):
            self.items.remove(o)
            return self
        return NotImplemented

    def __sub__(self, o: str) -> "Acc":
        r = Acc()
        r.items = [len(o)]
        return r

    def __imul__(self, o: int) -> int:
        return o * len(self.items)


class Holder:
    def __init__(self) -> None:
        self.acc = Acc()


g = Acc()
g += 9


def in_place() -> None:
    global g
    a = Acc()
    b = a
    a += 1
    a |= [2, 3]
    a -= 2
    print(b.items, a is b)
    a -= "word"
    print(a.items, a is b, b.items)
    h = Holder()
    h.acc += 5
    h.acc += 6
    print(h.acc.items)
    g += 10
    print(g.items)
    for i in range(3):
        b += i
    print(b.items)
    b *= 4
    print(b)


classes_below()
own_reflected()
in_place()
