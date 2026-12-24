class A:
    def __init__(self) -> None:
        self.n = 0

    @property
    def v(self) -> int:
        self.n += 1
        return self.n


class B:
    def __init__(self) -> None:
        self.n = 10

    @property
    def v(self) -> int:
        self.n += 10
        return self.n


class C:
    def __init__(self) -> None:
        self.n = 5
        self.v = 100


class D(A):
    pass


def three(a: int, b: int, c: int) -> str:
    return f"{a}|{b}|{c}"


def both(x: A | B) -> str:
    return three(x.n, x.v, x.n)


def mixed(x: A | C) -> str:
    return three(x.n, x.v, x.n)


def allowed(x: A | C) -> str:
    v: int | None = x.v
    return f"{v}"


def optional(x: A | C | None) -> str:
    return "none" if x is None else three(x.n, x.v, x.n)


def inherited(x: D | C) -> str:
    return three(x.n, x.v, x.n)


def listed(xs: list[A | C]) -> str:
    return " ".join([three(x.n, x.v, x.n) for x in xs])


print("both", both(A()), both(B()))
print("mixed", mixed(A()), mixed(C()))
print("allowed", allowed(A()), allowed(C()))
print("optional", optional(A()), optional(C()), optional(None))
print("inherited", inherited(D()), inherited(C()))
print("listed", listed([A(), C()]))
