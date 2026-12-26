from typing import Iterable, Mapping, Sequence, TypeVar


class HttpClient:
    def __init__(self, n: int) -> None:
        self.n = n


N = TypeVar("N", int, float)


def dup[X: (int, str)](a: X) -> X:
    return a + a


def never[X: (int, str)](a: X, b: X) -> list[X]:
    return [a + b, a]


def pair[X: (int, str), Y: (int, str)](a: X, b: Y) -> tuple[X, Y]:
    return a + a, b + b


def scale(n: N, by: N) -> N:
    return n * by


def last(s: Sequence[int]) -> int:
    return s[-1] + len(s)


def keys(m: Mapping[str, int]) -> list[str]:
    return [k + "!" for k in m]


def total(xs: Iterable[float]) -> float:
    return sum(xs)


def dup_int(n: int) -> int:
    return n


def make[T: HttpClient](kind: type[T], n: int) -> T:
    return kind(n)


class Acc:
    def add[X: (int, str)](self, a: X) -> X:
        return a + a


print(dup(3) + 1, dup("b").upper(), dup_int(9))
print(pair(1, "x"), scale(2, 3), scale(1.5, 2.0))
print(last([1, 2]), last((3, 4, 5)), keys({"a": 1}), total([1.5, 2.0]), total((0.5, 0.25)))
print(make(HttpClient, 4).n, Acc().add(2), Acc().add("z"))
