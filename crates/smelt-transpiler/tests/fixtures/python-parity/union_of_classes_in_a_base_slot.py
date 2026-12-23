# A value of one class or another, where a class above both is expected.

class A:
    def __init__(self, n: int) -> None:
        self.n = n


class B(A):
    def __init__(self, n: int, m: int) -> None:
        super().__init__(n)
        self.m = m


class C(A):
    pass


def pick(i: int) -> A:
    return A(i) if i > 0 else B(i, 9)


def wide(i: int) -> B | C:
    return B(1, 2) if i > 0 else C(3)


def m_of(a: A) -> int:
    return a.m if isinstance(a, B) else -1


items: list[A] = []
for i in range(3):
    items.append(A(i) if i % 2 == 0 else B(i, 7))
print([m_of(item) for item in items], m_of(pick(1)), m_of(pick(0)))
w: A = wide(1)
x: A = wide(0)
print(m_of(w), m_of(x), type(w).__name__, type(x).__name__)


def tag(a: A | str) -> str:
    if isinstance(a, str):
        return a
    return f"{type(a).__name__}{a.n}"


mixed: list[A | str] = []
mixed.append(B(1, 2))
mixed.append("x")
mixed.append(A(3))
print(tag(B(4, 5)), tag("s"), [tag(item) for item in mixed])
