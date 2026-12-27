"""Functions constrained to `int` and `str`: ones that only order their values,
and ones that add them."""

from typing import TypeVar

N = TypeVar("N", int, float)


def low[K: (int, str)](a: K, b: K) -> K:
    return a if a < b else b


def forwards[K: (int, str)](a: K, b: K) -> K:
    return low(a, b)


def clamp(x: N, lo: N, hi: N) -> N:
    if x < lo:
        return lo
    return hi if x > hi else x


def kind[K: (int, str)](a: K) -> str:
    return "int" if isinstance(a, int) else "str"


def biggest[K: (int, str)](xs: list[K]) -> K:
    return xs[0] if xs[0] > xs[-1] else xs[-1]


def ordered[K: (int, str)](xs: list[K]) -> list[K]:
    return sorted(xs)


def never[K: (int, str)](a: K, b: K) -> bool:
    return a <= b


def grown[K: (int, str)](a: K, b: K) -> K:
    return a + b if a < b else a


print(low(1, 2), low("b", "a"), low(True, 0), forwards("x", "y"), forwards(2, 1))
print(clamp(5, 1, 3), clamp(2.5, 0.0, 1.5), clamp(True, 2, 3))
print(kind(1), kind("a"), kind(True))
ints = [1, 3, 2]
words = ["a", "b"]
print(biggest(ints), biggest(words))
print(ordered([2, 1]), ordered(["b", "a"]), grown(1, 2), grown("a", "b"))
print(low(1, 2) + 1, low("b", "a").upper())


def dup[K: (int, str)](a: K) -> K:
    return a + a


def hands[K: (int, str)](a: K, b: K) -> K:
    return dup(a) if a < b else b


def twice[K: (int, str)](a: K, b: K) -> K:
    return hands(hands(a, b), b)


def lists[K: (int, str)](xs: list[K]) -> list[K]:
    return [hands(x, x) for x in xs]


print(hands(1, 2), hands("a", "b"), twice(1, 5), twice("b", "a"))
more = [1, 2]
texts = ["x"]
print(lists(more), lists(texts), hands(1, 2) + 1)


def wrapped[K: (int, str)](a: K) -> list[K]:
    return [a] if a <= a else []


held: list[int] = wrapped(True)
held.append(2)
print(held, wrapped("s"), wrapped(3))


def kept[K: (int, str)](a: K) -> K:
    return a if a <= a else a


def least[N: (int, float)](a: N, b: N) -> N:
    return a if a < b else b


def joined[N: (int, float)](a: list[N], b: N) -> list[N]:
    return a + [b] if b <= b else a


number: int = kept(True)
number = number + 5
print(number, kept(True) + 1)
print(least(True, 2.5), least(1, 0.5), least(2, True))
print(joined([1.5], 2)[1] + 0.25, joined([1], True))


def smallest[N: (int, float)](items: list[N], start: N) -> N:
    for item in items:
        if item < start:
            start = item
    return start


print(smallest([3, 1], 2), smallest([2.5], 9.5), smallest([], 4))
