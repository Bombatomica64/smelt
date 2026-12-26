from collections.abc import Callable, Hashable, Iterable, Iterator, Sequence, Sized
from typing import Any, Callable, Generic, Protocol, TypeVar


# bound class
class AnBoundClass:
    def __init__(self, n: str) -> None:
        self.name = n

    def say(self) -> str:
        return self.name


class DogBoundClass(AnBoundClass):
    def bark(self) -> str:
        return self.name + " woof"


def call[A: AnBoundClass](a: A) -> A:
    print(a.say())
    return a


print(call(DogBoundClass("d")).bark(), call(AnBoundClass("a")).name)


# bound cmp
class Lt(Protocol):
    def __lt__(self, o: Any, /) -> bool: ...


def mn[T: Lt](a: T, b: T) -> T:
    return a if a < b else b


print(mn(2, 1), mn("b", "a"))


# bound field
class AnBoundField:
    def __init__(self, n: str) -> None:
        self.name = n

    def say(self) -> str:
        return self.name


class DogBoundField(AnBoundField):
    def bark(self) -> str:
        return self.name + " woof"


def nm[A: AnBoundField](a: A) -> str:
    return a.name


print(nm(DogBoundField("d")))


# bound float
def half[N: float](n: N) -> float:
    return n / 2


print(half(3), half(2.5))


# bound gen
def has[T](xs: list[T], v: T) -> bool:
    return v in xs


print(has([1, 2], 2), has(["a"], "b"))


# bound hash
def uniq[T: Hashable](xs: list[T]) -> list[T]:
    seen: set[T] = set()
    out: list[T] = []
    for x in xs:
        if x not in seen:
            seen.add(x)
            out.append(x)
    return out


print(uniq([1, 2, 1]), uniq(["a", "a"]))


# bound int
def add1[N: int](n: N) -> int:
    return n + 1


print(add1(3), add1(True))


# bound list
class AnBoundList:
    def __init__(self, n: str) -> None:
        self.name = n

    def say(self) -> str:
        return self.name


class DogBoundList(AnBoundList):
    def bark(self) -> str:
        return self.name + " woof"


def longest[A: AnBoundList](xs: list[A]) -> A:
    best = xs[0]
    for x in xs:
        if len(x.name) > len(best.name):
            best = x
    return best


print(longest([DogBoundList("a"), DogBoundList("bbb")]).bark())


# bound method cb
class W:
    def __init__(self) -> None:
        self.n = 0

    def put(self, v: int) -> int:
        self.n += v
        return self.n


def ap[A, B](x: A, f: Callable[[A], B]) -> B:
    return f(x)


w = W()
print(ap(2, w.put), ap(3, w.put), w.n)


# bound proto
class Named(Protocol):
    def nm(self) -> str: ...


class U:
    def __init__(self) -> None:
        self.k = 4

    def nm(self) -> str:
        return "u"


def show_bound_proto[N: Named](n: N) -> N:
    print(n.nm())
    return n


print(show_bound_proto(U()).k)


# bound seq
def lst[S: Sequence[int]](s: S) -> int:
    return s[-1] + len(s)


print(lst([1, 2]), lst((3, 4, 5)))


# bound sized
def longer[S: Sized](a: S, b: S) -> S:
    return a if len(a) >= len(b) else b


print(longer("ab", "c"), longer([1], [2, 3]))


# constr add
def dup_constr_add[X: (int, str)](a: X) -> X:
    return a + a


print(dup_constr_add(3) + 1, dup_constr_add("b").upper())


# constr bool
def dup_constr_bool[X: (int, str)](a: X) -> X:
    return a


print(dup_constr_bool(True))


# constr isinst
def f[X: (int, str)](a: X) -> str:
    if isinstance(a, int):
        return "i" + str(a + 1)
    return "s" + a.upper()


print(f(1), f("a"))


# constr legacy
AConstrLegacy = TypeVar("AConstrLegacy", int, str)


def dup_constr_legacy(a: AConstrLegacy, b: AConstrLegacy) -> AConstrLegacy:
    return a + b


print(dup_constr_legacy(2, 3), dup_constr_legacy("a", "b"))


# gen iter
def mapped[T, U](xs: Iterable[T], f: Callable[[T], U]) -> Iterator[U]:
    for x in xs:
        yield f(x)


def sh(n: int) -> str:
    return str(n)


print(list(mapped([1, 2], sh)), list(mapped("ab", lambda s: s + s)))


# type of t
def mk[T](c: type[T]) -> T:
    return c()


class Z:
    def __init__(self) -> None:
        self.k = 1


print(mk(Z).k)


# var cb
class AVarCb:
    def n(self) -> str:
        return "AVarCb"


class BVarCb(AVarCb):
    def n(self) -> str:
        return "BVarCb"


class CVarCb(AVarCb):
    def n(self) -> str:
        return "CVarCb"


def use(f: Callable[[BVarCb], AVarCb]) -> str:
    return f(BVarCb()).n()


def g(a: AVarCb) -> CVarCb:
    return CVarCb()


print(use(g))


# var co
T_co = TypeVar("T_co", covariant=True)


class AVarCo:
    def n(self) -> str:
        return "AVarCo"


class BVarCo(AVarCo):
    def n(self) -> str:
        return "BVarCo"


class CVarCo(AVarCo):
    def n(self) -> str:
        return "CVarCo"


class BoxVarCo(Generic[T_co]):
    def __init__(self, item: T_co) -> None:
        self._item = item

    def get(self) -> T_co:
        return self._item


def show_var_co(b: BoxVarCo[AVarCo]) -> str:
    return b.get().n()


print(show_var_co(BoxVarCo(BVarCo())))
b_var_co: BoxVarCo[BVarCo] = BoxVarCo(BVarCo())
print(show_var_co(b_var_co))


# var co695
class AVarCo695:
    def n(self) -> str:
        return "AVarCo695"


class BVarCo695(AVarCo695):
    def n(self) -> str:
        return "BVarCo695"


class CVarCo695(AVarCo695):
    def n(self) -> str:
        return "CVarCo695"


class BoxVarCo695[T]:
    def __init__(self, item: T) -> None:
        self._item = item

    def get(self) -> T:
        return self._item


def show_var_co695(b: BoxVarCo695[AVarCo695]) -> str:
    return b.get().n()


b_var_co695: BoxVarCo695[BVarCo695] = BoxVarCo695(BVarCo695())
print(show_var_co695(b_var_co695))


# var contra
T_in = TypeVar("T_in", contravariant=True)


class AVarContra:
    def n(self) -> str:
        return "AVarContra"


class BVarContra(AVarContra):
    def n(self) -> str:
        return "BVarContra"


class CVarContra(AVarContra):
    def n(self) -> str:
        return "CVarContra"


class Sink(Generic[T_in]):
    def put(self, item: T_in) -> str:
        return "got"


def give(s: Sink[BVarContra]) -> str:
    return s.put(BVarContra())


s: Sink[AVarContra] = Sink()
print(give(s))


# var seq
class AVarSeq:
    def n(self) -> str:
        return "AVarSeq"


class BVarSeq(AVarSeq):
    def n(self) -> str:
        return "BVarSeq"


class CVarSeq(AVarSeq):
    def n(self) -> str:
        return "CVarSeq"


def show_var_seq(b: Sequence[AVarSeq]) -> list[str]:
    return [x.n() for x in b]


bs: list[BVarSeq] = [BVarSeq(), BVarSeq()]
print(show_var_seq(bs))
