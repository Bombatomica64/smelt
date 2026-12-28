"""Operators with `@overload` signatures, and beside builtin containers."""

from __future__ import annotations

from typing import overload


class V:
    def __init__(self, x: float, y: float) -> None:
        self.x, self.y = x, y

    @overload
    def __mul__(self, o: V) -> float: ...
    @overload
    def __mul__(self, o: float) -> V: ...
    def __mul__(self, o: V | float) -> V | float:
        if isinstance(o, V):
            return self.x * o.x + self.y * o.y
        return V(self.x * o, self.y * o)

    def __rmul__(self, o: float) -> V:
        return V(self.x * o, self.y * o)

    def __truediv__(self, o: float) -> V:
        return V(self.x / o, self.y / o)

    def __neg__(self) -> V:
        return V(-self.x, -self.y)

    def __pos__(self) -> V:
        return self

    def __invert__(self) -> str:
        return "~"

    def __sub__(self, o: V) -> V:
        return self + -o

    def __add__(self, o: V) -> V:
        return V(self.x + o.x, self.y + o.y)

    def __eq__(self, o: object) -> bool:
        if not isinstance(o, V):
            return NotImplemented
        return (self.x, self.y) == (o.x, o.y)

    def __hash__(self) -> int:
        return hash((self.x, self.y))

    def __repr__(self) -> str:
        return f"<{self.x}, {self.y}>"


class Set2:
    def __init__(self, xs: set[int]) -> None:
        self.xs = xs

    def __and__(self, o: Set2) -> Set2:
        return Set2(self.xs & o.xs)

    def __or__(self, o: Set2 | set[int]) -> Set2:
        return Set2(self.xs | (o.xs if isinstance(o, Set2) else o))

    def __ror__(self, o: set[int]) -> Set2:
        return Set2(self.xs | o)

    def __radd__(self, o: list[int]) -> list[int]:
        return [*o, *sorted(self.xs)]

    def __rmod__(self, o: str) -> str:
        return "never"

    def __repr__(self) -> str:
        return "S" + str(sorted(self.xs))


class Pipe:
    def __init__(self, log: list[str]) -> None:
        self.log = log

    def __rshift__(self, o: str) -> Pipe:
        return Pipe([*self.log, o])


def vectors() -> None:
    a, b = V(1.0, 2.0), V(3.0, 4.0)
    print(a * b, a * 2.0, 2.0 * a, a / 2.0, -a, +a is a, ~a, a - b, a * b + 1.0)
    print(a + b == V(4.0, 6.0), a != b, (a + b) * 2.0 - a / 1.0)
    s, t = Set2({1, 2}), Set2({2, 3})
    print(s & t, s | t, s | {9}, {8} | s, [0] + s, "%s!" % s)
    xs = [7]
    xs += s  # ty: ignore
    print(xs)
    print((Pipe([]) >> "a" >> "b").log)
    acc = V(0.0, 0.0)
    for v in [a, b]:
        acc += v
        acc -= V(1.0, 1.0)
        acc *= 2.0
    print(acc)


class VOneCall:
    def __init__(self, x: float) -> None:
        self.x = x

    @overload
    def __mul__(self, o: VOneCall) -> float: ...
    @overload
    def __mul__(self, o: float) -> VOneCall: ...
    def __mul__(self, o: VOneCall | float) -> VOneCall | float:
        if isinstance(o, VOneCall):
            return self.x * o.x
        return VOneCall(self.x * o)


def one_call() -> None:
    v = VOneCall(2)
    w = v * 3.0
    print(w.x)
    u = v.__mul__(3.0)
    print(u.x)


class VUpdated:
    def __init__(self, x: float) -> None:
        self.x = x

    @overload
    def __mul__(self, o: VUpdated) -> float: ...
    @overload
    def __mul__(self, o: float) -> VUpdated: ...
    def __mul__(self, o: VUpdated | float) -> VUpdated | float:
        if isinstance(o, VUpdated):
            return self.x * o.x
        return VUpdated(self.x * o)


def updated() -> None:
    v = VUpdated(2)
    v *= 3.0
    print(v.x)


vectors()
one_call()
updated()
