class A:
    def __init__(self, n: int) -> None:
        self.n = n

    def __eq__(self, o: object) -> bool:
        return isinstance(o, (A, B)) and o.n == self.n


class B:
    def __init__(self, n: int) -> None:
        self.n = n


def f(p: A | B, q: A | B) -> bool:
    return p == q


print(f(A(1), B(1)), f(A(1), A(2)), f(B(1), B(1)))
