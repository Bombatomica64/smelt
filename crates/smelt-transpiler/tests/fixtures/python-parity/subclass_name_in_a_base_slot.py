# The class an instance was constructed as, asked through a slot of the class
# above it, where the subclass adds no field of its own.

class A:
    def __init__(self, n: int) -> None:
        self.n = n


class B(A):
    pass


class R:
    def __init__(self, n: int) -> None:
        self.n = n

    def __repr__(self) -> str:
        return f"{type(self).__name__}({self.n})"


class S(R):
    pass


def name_of(a: A) -> str:
    return type(a).__name__


a: A = B(1)
items: list[A] = [A(0), B(2)]
print(name_of(a), name_of(A(3)), [name_of(item) for item in items])
r: R = S(1)
rs: list[R] = [R(0), S(2)]
print(r, rs, f"{r}")
