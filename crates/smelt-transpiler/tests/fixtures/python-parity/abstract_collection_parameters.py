from collections.abc import (
    Callable,
    Collection,
    Iterable,
    Iterator,
    Mapping,
    MutableMapping,
    MutableSequence,
    Sequence,
    Set as AbstractSet,
    Sized,
)
from typing import AnyStr, Hashable, Sized, TypeVar


# ab a1
def show(xs: Sequence[int]) -> None:
    print(xs, len(xs), xs[0])


def describe(value: str | Sequence[str]) -> str:
    if isinstance(value, str):
        return "one " + value
    return "many " + ",".join(value)


def total(xs: Sequence[int] | None = None) -> int:
    if xs is None:
        return -1
    return sum(xs)


def index_of[T](xs: Sequence[T], x: T) -> int:
    for i, y in enumerate(xs):
        if y == x:
            return i
    return -1


def merge[K, V](a: Mapping[K, V], b: Iterable[tuple[K, V]]) -> dict[K, V]:
    out = dict(a)
    for k, v in b:
        out[k] = v
    return out


def size(x: Sized) -> int:
    return len(x)


def cat(a: AnyStr, b: AnyStr) -> AnyStr:
    return a + b


def kind[X: (int, str)](a: X) -> str:
    if isinstance(a, int):
        return "i" + str(a + 1)
    elif isinstance(a, str):
        return "s" + a.upper()
    return "?"


def loud(n: int) -> int:
    print("arg", n)
    return n


NAMES: Sequence[str] = ("a", "b")
show([1, 2])
show((3, 4))
show((loud(5), loud(6)))
print(describe("x"), describe(["a", "b"]), describe(("c", "d")))
print(total(), total([1]), total((1, 2)), total(xs=(4, 5)))
print(index_of([1, 2], 2), index_of(("a", "b"), "b"), index_of("abc", "c"))
print(merge({"a": 1}, [("b", 2)]), merge({"a": 1}, {("c", 3)}))
print(size([1]), size("abc"), size({"a": 1}), size((1, 2)))
print(cat("a", "b"), kind(1), kind("a"), NAMES, len(NAMES))
local: Sequence[int] = (7, 8)
show(local)
for f_ab_a1 in (show,):
    f_ab_a1([9])


# ab a2
class Shape:
    def __init__(self, name: str) -> None:
        self.name = name

    def area(self) -> float:
        return 0.0


class Square(Shape):
    def __init__(self, side: float) -> None:
        super().__init__("square")
        self.side = side

    def area(self) -> float:
        return self.side * self.side


class Box[T]:
    def __init__(self, item: T) -> None:
        self._item = item

    def get(self) -> T:
        return self._item


def areas(shapes: Sequence[Shape]) -> list[float]:
    return [s.area() for s in shapes]


def biggest[S: Shape](shapes: Iterable[S]) -> S:
    best: S | None = None
    for s in shapes:
        if best is None or s.area() > best.area():
            best = s
    assert best is not None
    return best


def uniq[T](xs: Iterable[T]) -> set[T]:
    return set(xs)


def chunks[T](xs: Sequence[T], n: int) -> Iterator[Sequence[T]]:
    for i in range(0, len(xs), n):
        yield xs[i : i + n]


def group[T, K](xs: Iterable[T], key: Callable[[T], K]) -> dict[K, list[T]]:
    out: dict[K, list[T]] = {}
    for x in xs:
        out.setdefault(key(x), []).append(x)
    return out


def flatten[T](xss: Iterable[Iterable[T]]) -> list[T]:
    return [x for xs in xss for x in xs]


def label(box: Box[Shape]) -> str:
    return box.get().name


def outer(xs: Iterable[int]) -> int:
    return inner(xs) + inner(xs)


def inner(xs: Iterable[int]) -> int:
    n = 0
    for x in xs:
        n += x
    return n


def fact(xs: Sequence[int]) -> int:
    return 1 if not xs else xs[0] * fact(xs[1:])


squares = [Square(1.0), Square(3.0)]
print(areas(squares), areas([Shape("a"), Square(2.0)]))
print(biggest(squares).side, biggest((Square(4.0), Square(2.0))).side)
print(sorted(uniq("hello")), sorted(uniq([1, 1, 2])), sorted(uniq({"k": 1})))
print(list(chunks([1, 2, 3], 2)), list(chunks("abcde", 2)))
print(
    group(["a", "bb", "c"], len),
    group("abA", str.lower),
    group((1, 2, 3), lambda n: n % 2),
)
print(flatten([[1], [2, 3]]), flatten(["ab", "c"]), flatten([{1}, {2}]))
b_ab_a2: Box[Square] = Box(Square(1.0))
print(label(b_ab_a2))
print(outer([1, 2]), outer((3, 4)), outer(range(3)), outer({5: "x"}))
print(outer((x for x in [1, 2])))
print(fact([2, 3, 4]))


# ab coll
def f_ab_coll(m: Collection[str], s: AbstractSet[str]) -> bool:
    return "a" in m and len(m) > 1 and ("a" in s)


print(f_ab_coll(["a", "b"], {"a"}))


# ab gen
def f_ab_gen(xs: Iterable[int]) -> Iterator[int]:
    for x in xs:
        yield (x + 1)


def cnt() -> Iterator[int]:
    yield 1
    yield 2


print(list(f_ab_gen([1, 2])), list(f_ab_gen(cnt())), list(f_ab_gen(f_ab_gen([5]))))


# ab iter
def f_ab_iter(xs: Iterable[int]) -> int:
    t = 0
    for x in xs:
        t += x
    return t


print(
    f_ab_iter([1, 2]),
    f_ab_iter({3, 4}),
    f_ab_iter((5, 6)),
    f_ab_iter(range(3)),
    f_ab_iter((x * 2 for x in [1, 2])),
    f_ab_iter({7: "a"}),
)


# ab iter1
def f_ab_iter1(xs: Iterable[int]) -> int:
    return sum(xs)


print(f_ab_iter1([1, 2]))


# ab iter2
def f_ab_iter2(xs: Iterable[int]) -> int:
    t = 0
    for x in xs:
        t += x
    return t


print(
    f_ab_iter2([1, 2]),
    f_ab_iter2((5, 6)),
    f_ab_iter2(range(3)),
    f_ab_iter2((x * 2 for x in [1, 2])),
    f_ab_iter2({7: "a"}),
)


# ab map
def f_ab_map(m: Mapping[str, int]) -> int:
    return m["a"] + len(m) + sum(m.values()) + m.get("z", 0)


print(f_ab_map({"a": 1, "b": 2}))


# ab mut
def f_ab_mut(m: MutableSequence[int], d: MutableMapping[str, int]) -> None:
    m.append(3)
    d["k"] = 1


a = [1]
b_ab_mut: dict[str, int] = {}
f_ab_mut(a, b_ab_mut)
print(a, b_ab_mut)


# ab seq
def f_ab_seq(xs: Sequence[int]) -> int:
    return xs[0] + len(xs) + sum((x for x in xs))


print(f_ab_seq([1, 2]), f_ab_seq((3, 4)))


# ab seq1
def f_ab_seq1(xs: Sequence[int]) -> int:
    return xs[0] + len(xs)


print(f_ab_seq1([1, 2]))


# ab seqt
def last[T](xs: Sequence[T]) -> T:
    return xs[-1]


def firsts[T](xs: Iterable[T], n: int) -> list[T]:
    out: list[T] = []
    for x in xs:
        if len(out) < n:
            out.append(x)
    return out


def inv[K, V](m: Mapping[K, V]) -> dict[V, K]:
    return {v: k for k, v in m.items()}


print(last([1, 2]), last("ab"), last((1.5, 2.5)))
print(firsts([1, 2, 3], 2), firsts("abc", 1), firsts({"k": 1}, 5), firsts(range(9), 2))
print(inv({"a": 1}))


def shape(xs: Iterable[int]) -> str:
    if isinstance(xs, tuple):
        return f"tuple of {len(xs)}"
    if isinstance(xs, list):
        return f"list of {len(xs)}"
    return "other"


print(shape((1, 2)), shape([1]), shape({1}))


class Totals:
    def total(self, xs: Iterable[int]) -> int:
        return sum(xs)


class DoubleTotals(Totals):
    def total(self, xs: Iterable[int]) -> int:
        return 2 * sum(xs)


def both_totals(b: Totals) -> int:
    return b.total((1, 2)) + b.total([3])


print(both_totals(Totals()), both_totals(DoubleTotals()))
