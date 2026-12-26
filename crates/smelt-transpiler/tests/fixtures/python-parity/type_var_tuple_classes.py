from typing import Callable, Generic, TypeVar, TypeVarTuple, Unpack


# tv class
T = TypeVar("T")
Us = TypeVarTuple("Us")


class RowTvClass[*Ts]:
    def __init__(self, *cells: *Ts) -> None:
        self.cells: tuple[*Ts,] = cells

    def get(self) -> tuple[*Ts,]:
        return self.cells

    def size(self) -> int:
        return len(self.cells)

    def pre[Z](self, z: Z) -> tuple[Z, *Ts]:
        return (z, *self.cells)

    def replaced(self, *cells: *Ts) -> "RowTvClass[*Ts]":
        return RowTvClass(*cells)


class Task(Generic[T, Unpack[Us]]):
    def __init__(
        self, name: T, target: Callable[[Unpack[Us]], None], args: tuple[Unpack[Us]]
    ) -> None:
        self.name = name
        self.target = target
        self.args = args

    def run(self) -> None:
        print("run", self.name)
        self.target(*self.args)

    def again(self, *args: Unpack[Us]) -> None:
        self.target(*args)


def show_tv_class(a: int, b: str) -> None:
    print("show", a, b)


def width(r: RowTvClass[int, str]) -> int:
    return r.cells[0] + len(r.cells[1])


def first[T, *Ts](r: RowTvClass[T, *Ts]) -> T:
    return r.cells[0]


r_tv_class: RowTvClass[int, str] = RowTvClass(1, "a")
print(
    r_tv_class.cells,
    r_tv_class.cells[0] + 1,
    r_tv_class.get(),
    r_tv_class.size(),
    r_tv_class.pre(2.5),
)
print(width(r_tv_class), first(r_tv_class), first(RowTvClass("s")))
print(r_tv_class.replaced(5, "e").cells)
e: RowTvClass[()] = RowTvClass()
print(e.cells, e.size())
rows: list[RowTvClass[int, str]] = [r_tv_class, RowTvClass(2, "bc")]
print([width(x) for x in rows])
t = Task("t1", show_tv_class, (1, "x"))
t.run()
t.again(4, "w")
Task(3, lambda: print("none"), ()).run()


# tx signal
class Signal[*Ts]:
    def __init__(self) -> None:
        self.handlers: list[Callable[[*Ts], None]] = []

    def connect(self, handler: Callable[[*Ts], None]) -> None:
        self.handlers.append(handler)

    def emit(self, *args: *Ts) -> None:
        for handler in self.handlers:
            handler(*args)


def on(a: int, b: str) -> None:
    print("on", a, b)


s: Signal[int, str] = Signal()
s.connect(on)
s.connect(lambda n, t: print("lambda", n + 1, t.upper()))
s.emit(1, "x")
s2 = Signal[str]()
s2.connect(print)
s2.connect(lambda x: print(len(x)))
s2.emit("hello")
s0: Signal[()] = Signal()
s0.connect(lambda: print("nothing"))
s0.emit()


# tx inherit
class RowTxInherit[*Ts]:
    def __init__(self, *cells: *Ts) -> None:
        self.cells: tuple[*Ts,] = cells

    def text(self) -> str:
        return str(self.cells)


class Pair(RowTxInherit[int, str]):
    def __init__(self, a: int, b: str) -> None:
        super().__init__(a, b)

    def both(self) -> str:
        return self.cells[1] * self.cells[0]


class Named[*Us](RowTxInherit[*Us,]):
    def __init__(self, name: str, *cells: *Us) -> None:
        super().__init__(*cells)
        self.name = name

    def text(self) -> str:
        return self.name + super().text()


p = Pair(2, "ab")
print(p.both(), p.text(), p.cells)
n = Named("n", 1.5, True)
print(n.text(), n.cells, n.name)


def show_tx_inherit[*Ts](r: RowTxInherit[*Ts,]) -> str:
    return r.text()


print(show_tx_inherit(n), show_tx_inherit(p))


# tx make
class RowTxMake[*Ts]:
    def __init__(self, *cells: *Ts) -> None:
        self.cells: tuple[*Ts,] = cells


def mk[*Ts](*a: *Ts) -> RowTxMake[*Ts,]:
    return RowTxMake(*a)


def add[*Ts, N](r: RowTxMake[*Ts,], n: N) -> RowTxMake[*Ts, N]:
    return RowTxMake(*r.cells, n)


r_tx_make = mk(1, "a")
print(r_tx_make.cells)
q = add(r_tx_make, 2.5)
print(q.cells, q.cells[2] * 2)


def partial1[A, *Ts, R](f: Callable[[A, *Ts], R], a: A) -> Callable[[*Ts], R]:

    def rest(*more: *Ts) -> R:
        return f(a, *more)

    return rest


def f3(a: int, b: str, c: float) -> str:
    return f"{a}{b}{c}"


g = partial1(f3, 1)
print(g("x", 2.0))


# tx mid
class RegTxMid[*Ts, R]:
    def __init__(self, f: Callable[[*Ts], R]) -> None:
        self.f = f
        self.log: list[tuple[*Ts,]] = []

    def __call__(self, *args: *Ts) -> R:
        self.log.append(args)
        return self.f(*args)


def reg[*Ts, R](f: Callable[[*Ts], R]) -> RegTxMid[*Ts, R]:
    return RegTxMid(f)


def area_tx_mid(w: int, h: float) -> float:
    return w * h


ar = reg(area_tx_mid)
print(ar(2, 1.5), ar(3, 2.0), ar.log)
k_tx_mid = RegTxMid(lambda: 5)
print(k_tx_mid(), k_tx_mid.log)


# tx opt
Shape = TypeVarTuple("Shape")


class Array(Generic[*Shape,]):
    def __init__(self, shape: tuple[*Shape,]) -> None:
        self._shape = shape

    @property
    def shape(self) -> tuple[*Shape,]:
        return self._shape

    def __repr__(self) -> str:
        return f"Array{self._shape}"

    def __eq__(self, other: object) -> bool:
        return isinstance(other, Array) and self._shape == other._shape


def stack(a: Array[int, int]) -> int:
    x, y = a.shape
    return x * y


a: Array[int, int] = Array((3, 4))
print(a, a.shape, stack(a), a == Array((3, 4)))


def maybe[*Ts](t: tuple[*Ts,] | None) -> tuple[*Ts,] | None:
    return t


print(maybe((1, "a")))


# ty4
class RegTy4[*Ts, R]:
    def __init__(self, f: Callable[[*Ts], R]) -> None:
        self.f = f

    def __call__(self, *args: *Ts) -> R:
        return self.f(*args)


k_ty4 = RegTy4(lambda: 5)
print(k_ty4())


def area_ty4(w: int, h: float) -> float:
    return w * h


print(RegTy4(area_ty4)(2, 1.5))


# ua2
class RegUa2[**P, R]:
    def __init__(self, f: Callable[P, R]) -> None:
        self.f = f

    def __call__(self, *args: P.args, **kwargs: P.kwargs) -> R:
        return self.f(*args, **kwargs)


def area_ua2(w: int, h: float) -> float:
    return w * h


print(RegUa2(area_ua2)(2, 1.5))
