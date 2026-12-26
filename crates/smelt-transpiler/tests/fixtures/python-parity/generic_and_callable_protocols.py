from typing import Callable, Generic, Protocol, TypeVar


# pc1
class OpPc1(Protocol):
    def __call__(self, a: int, b: int) -> int: ...


def add_pc1(a: int, b: int) -> int:
    return a + b


def run_pc1(op: OpPc1) -> int:
    return op(1, 2)


print(run_pc1(add_pc1), run_pc1(lambda a, b: a * b))


# pc2
class OpPc2(Protocol):
    def __call__(self, a: int, b: int) -> int: ...


class Mul:
    def __init__(self, k: int) -> None:
        self.k = k

    def __call__(self, a: int, b: int) -> int:
        return a * b * self.k


def run_pc2(op: OpPc2) -> int:
    return op(3, 2)


print(run_pc2(Mul(2)))


# pc3
class OpPc3(Protocol):
    def __call__(self, a: int, *, scale: int = 1) -> int: ...


def add_pc3(a: int, *, scale: int = 1) -> int:
    return a * scale


def run_pc3(op: OpPc3) -> int:
    return op(3, scale=2) + op(4)


ops: list[OpPc3] = [add_pc3]
print(run_pc3(add_pc3), ops[0](5))


# pc4
A = TypeVar("A")
R = TypeVar("R", covariant=True)
IPc4 = TypeVar("IPc4", contravariant=True)


class Step(Protocol[IPc4, R]):
    """Turns one value into another."""

    def __call__(self, item: IPc4, /) -> R: ...


class Fold[X, Y](Protocol):
    def __call__(self, total: X, item: Y, *, last: bool = False) -> X: ...


class Log(Protocol):
    def __call__(self, text: str, *rest: int, level: int = 1) -> None: ...


def apply(f: Step[A, R], xs: list[A]) -> list[R]:
    return [f(x) for x in xs]


def fold[X, Y](f: Fold[X, Y], xs: list[Y], start: X) -> X:
    total = start
    for i, x in enumerate(xs):
        total = f(total, item=x, last=i == len(xs) - 1)
    return f(total, xs[0])


def text(n: int) -> str:
    return f"<{n}>"


def join(total: str, item: int, *, last: bool = False) -> str:
    return total + str(item) + ("." if last else ",")


def log(text: str, *rest: int, level: int = 1) -> None:
    print(text, list(rest), level)


class Runner:
    def __init__(self, log: Log) -> None:
        self.log = log

    def run(self, log: Log) -> None:
        log("a", 1, 2)
        log("b", level=4)


class Scale:
    def __init__(self, k: int) -> None:
        self.k = k

    def __call__(self, item: int, /) -> int:
        return item * self.k


print(apply(text, [1, 2]), apply(lambda n: n + 1, [1, 2]), apply(Scale(3), [1, 2]))
print(fold(join, [1, 2, 3], ""))
Runner(log).run(log)


# proto cb
class Fn[A, B](Protocol):
    def __call__(self, a: A, /) -> B: ...


def ap[A, B](f: Fn[A, B], a: A) -> B:
    return f(a)


def sh(n: int) -> str:
    return str(n)


print(ap(sh, 1))


# proto field
class HasV[T](Protocol):
    v: T


class IProtoField:
    def __init__(self) -> None:
        self.v = 3


def get[T](h: HasV[T]) -> T:
    return h.v


print(get(IProtoField()) + 1)


# proto genclass
class SrcProtoGenclass[T](Protocol):
    def nxt(self) -> T: ...


class CountProtoGenclass:
    def __init__(self) -> None:
        self.n = 0

    def nxt(self) -> int:
        self.n += 1
        return self.n


class WordProtoGenclass:
    def nxt(self) -> str:
        return "w"


class Rep[T]:
    def __init__(self, v: T) -> None:
        self.v = v

    def nxt(self) -> T:
        return self.v


def one[T](s: SrcProtoGenclass[T]) -> T:
    return s.nxt()


print(one(Rep("a")), one(Rep(1)) + 1)


# proto int
class SrcProtoInt[T](Protocol):
    def nxt(self) -> T: ...


class CountProtoInt:
    def __init__(self) -> None:
        self.n = 0

    def nxt(self) -> int:
        self.n += 1
        return self.n


class WordProtoInt:
    def nxt(self) -> str:
        return "w"


def take_proto_int(s: SrcProtoInt[int]) -> int:
    return s.nxt() + 1


print(take_proto_int(CountProtoInt()))


# proto t
class SrcProtoT[T](Protocol):
    def nxt(self) -> T: ...


class CountProtoT:
    def __init__(self) -> None:
        self.n = 0

    def nxt(self) -> int:
        self.n += 1
        return self.n


class WordProtoT:
    def nxt(self) -> str:
        return "w"


def take_proto_t[T](s: SrcProtoT[T], n: int) -> list[T]:
    return [s.nxt() for _ in range(n)]


print(take_proto_t(CountProtoT(), 3), take_proto_t(WordProtoT(), 2))


# b20 generic protocol
T_co = TypeVar("T_co", covariant=True)


class Source(Protocol[T_co]):
    def next(self) -> T_co: ...


class CountB20GenericProtocol:
    def __init__(self) -> None:
        self.n = 0

    def next(self) -> int:
        self.n += 1
        return self.n


class WordB20GenericProtocol:
    def next(self) -> str:
        return "w"


T = TypeVar("T")


def take_b20_generic_protocol(s: Source[T], n: int) -> list[T]:
    return [s.next() for _ in range(n)]


print(
    take_b20_generic_protocol(CountB20GenericProtocol(), 3),
    take_b20_generic_protocol(WordB20GenericProtocol(), 2),
)
