from typing import Any


class A:
    def __init__(self, n: int) -> None:
        self.n = n

    def __eq__(self, other: object) -> bool:
        if isinstance(other, A):
            return self.n == other.n
        if isinstance(other, int):
            return self.n == other
        return NotImplemented


class B(A):
    pass


class C:
    pass


def same(x: object, y: object) -> bool:
    return x == y


a, b, c = A(1), B(1), C()
print(same(a, b), same(b, a), same(a, 1), same(1, b), same(a, c), same(c, a), same(a, "x"), same(None, a), same(c, c))
things: list[Any] = [c, 2, "s", a]
print(b in things, A(2) in things, things.index(b), things == [c, A(2), "s", b])
d: dict[str, object] = {"k": a}
print(d == {"k": 1}, d["k"] == 1, d["k"] != b)
