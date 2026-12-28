class A:
    def f(self, x: int, y: int) -> int:
        return x + y


class B:
    def f(self, *xs: int) -> int:
        return len(xs)


def g(m: A | B) -> int:
    return m.f(1, 2)


print(g(A()), g(B()))


class C:
    def f(self, x: int, y: int = 10, *, z: int = 5) -> str:
        return f"{x} {y} {z}"

    def g(self, x: int = 1) -> int:
        return x


class D:
    def f(self, x: int, y: int = 20, **k: int) -> None:
        print("D", x, y, k)

    def g(self, x: int = 2) -> int:
        return x


def tell(text: str, n: int) -> int:
    print("arg", text)
    return n


def h(m: C | D | B) -> None:
    print(m.f(tell("one", 1)), m.f(tell("a", 3), tell("b", 4)))


def by_name(m: C | D) -> None:
    print(m.f(x=1, z=3), m.f(y=2, x=4), m.g())


for one in (C(), D(), B()):
    h(one)
by_name(C())
by_name(D())
