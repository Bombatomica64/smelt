import math
from functools import partial
from math import sqrt
from typing import Callable


# builtin str cb
def ap_builtin_str_cb[A](x: A, f: Callable[[A], str]) -> str:
    return f(x)


print(ap_builtin_str_cb(1, str), ap_builtin_str_cb("q", repr))


# builtin len cb
def ap_builtin_len_cb[A, B](x: A, f: Callable[[A], B]) -> B:
    return f(x)


print(
    ap_builtin_len_cb("abc", len),
    ap_builtin_len_cb([1], len),
    ap_builtin_len_cb("3", int),
    ap_builtin_len_cb(1, float),
)


# method desc cb
def ap_method_desc_cb[A, B](x: A, f: Callable[[A], B]) -> B:
    return f(x)


print(ap_method_desc_cb("abc", str.upper))


# ctor cb
class WCtorCb:
    def __init__(self, n: int) -> None:
        self.n = n


def ap_ctor_cb[A, B](x: A, f: Callable[[A], B]) -> B:
    return f(x)


print(ap_ctor_cb(1, WCtorCb).n)


# ctor gen cb
class WCtorGenCb[T]:
    def __init__(self, n: T) -> None:
        self.n = n


def ap_ctor_gen_cb[A, B](x: A, f: Callable[[A], B]) -> B:
    return f(x)


print(ap_ctor_gen_cb(1, WCtorGenCb).n + 1)


# bound method cb
class WBoundMethodCb:
    def __init__(self) -> None:
        self.n = 0

    def put(self, v: int) -> int:
        self.n += v
        return self.n


def ap_bound_method_cb[A, B](x: A, f: Callable[[A], B]) -> B:
    return f(x)


w_bound_method_cb = WBoundMethodCb()
print(
    ap_bound_method_cb(2, w_bound_method_cb.put),
    ap_bound_method_cb(3, w_bound_method_cb.put),
    w_bound_method_cb.n,
)


# static cb
class WStaticCb:
    @staticmethod
    def s(a: int) -> int:
        return a * 2

    @classmethod
    def c(cls, a: int) -> str:
        return cls.__name__ + str(a)


def ap_static_cb[A, B](x: A, f: Callable[[A], B]) -> B:
    return f(x)


print(ap_static_cb(2, WStaticCb.s), ap_static_cb(3, WStaticCb.c))


# gen fn cb
def ident_gen_fn_cb[T](v: T) -> T:
    return v


def ap_gen_fn_cb[A, B](f: Callable[[A], B], v: A) -> B:
    return f(v)


print(ap_gen_fn_cb(ident_gen_fn_cb, 1), ap_gen_fn_cb(ident_gen_fn_cb, "a"))


# gen fn slot
def ident_gen_fn_slot[T](v: T) -> T:
    return v


i: Callable[[int], int] = ident_gen_fn_slot
s: Callable[[str], str] = ident_gen_fn_slot
print(i(3), s("a"))


# gen fn map
def ident_gen_fn_map[T](v: T) -> T:
    return v


print(list(map(ident_gen_fn_map, [1, 2])))


# callable inst
class Adder:
    def __init__(self, n: int) -> None:
        self.n = n

    def __call__(self, v: int) -> int:
        self.n += 1
        return v + self.n


def ap_callable_inst[T, U](f: Callable[[T], U], v: T) -> U:
    return f(v)


a = Adder(1)
print(ap_callable_inst(a, 1), ap_callable_inst(a, 1), a.n, a(5))


# callable gen inst
class Const[T]:
    def __init__(self, v: T) -> None:
        self.v = v

    def __call__(self, _: int) -> T:
        return self.v


def ap_callable_gen_inst[T, U](f: Callable[[T], U], v: T) -> U:
    return f(v)


print(Const(2)(9), ap_callable_gen_inst(Const("k"), 0))


# part cb
def ap_part_cb[A, B](f: Callable[[A], B], v: A) -> B:
    return f(v)


def add_part_cb(a: int, b: int) -> int:
    return a + b


print(ap_part_cb(partial(add_part_cb, 3), 4))


# part gen
def pair_part_gen[A, B](a: A, b: B) -> tuple[A, B]:
    return (a, b)


p_part_gen = partial(pair_part_gen, 1)
print(p_part_gen("x"), partial(pair_part_gen, b=2)("y"))


# list cb
def inc_list_cb(n: int) -> int:
    return n + 1


def fs[T](v: T, f: list[Callable[[T], T]]) -> T:
    for g in f:
        v = g(v)
    return v


print(fs(1, [inc_list_cb, inc_list_cb]))


# opt cb
def inc_opt_cb(n: int) -> int:
    return n + 1


def opt[T](v: T, f: Callable[[T], T] | None = None) -> T:
    return v if f is None else f(v)


print(opt(1), opt(1, inc_opt_cb), opt("a"))


# part
def pair_part[A, B](a: A, b: B) -> tuple[A, B]:
    return (a, b)


def ap_part[A, B](f: Callable[[A], B], v: A) -> B:
    return f(v)


p_part = partial(pair_part, 1)
print(
    p_part("x"),
    ap_part(p_part, "y"),
    ap_part(partial(pair_part, 2.5), 3),
    ap_part(partial(pair_part, b="k"), 4),
)


def go() -> None:
    n = 5
    q: Callable[[str], tuple[int, str]] = partial(pair_part, n)
    n = 6
    print(q("z"), n)


go()


# refs
def ap_refs[A, B](x: A, f: Callable[[A], B]) -> B:
    return f(x)


def ap2[A, B, C](x: A, y: B, f: Callable[[A, B], C]) -> C:
    return f(x, y)


class WRefs:
    made = 0

    def __init__(self, n: int, s: str = "d") -> None:
        WRefs.made += 1
        self.n, self.s = (n, s)

    def add(self, k: int) -> int:
        self.n += k
        return self.n


class V(WRefs):
    def add(self, k: int) -> int:
        return super().add(k * 10)


def mk() -> WRefs:
    print("mk")
    return V(1)


print(
    ap_refs(4.0, math.sqrt),
    ap_refs(9.0, sqrt),
    ap2(1, "z", WRefs).s,
    ap_refs(3, WRefs).s,
)
f: Callable[[int], int] = mk().add
print(f(1), f(1))
w_refs: WRefs = WRefs(5)
g = w_refs.add
w_refs = V(7)
print(g(1), w_refs.add(1))
names: list[str] = []
add_refs: Callable[[str], None] = names.append
add_refs("q")
print(
    names, ap_refs("k", names.append), names, ap2("-", ["a", "b"], str.join), WRefs.made
)
table: dict[str, Callable[[int], str]] = {"s": str, "h": hex}
print(table["s"](7), table["h"](255))
print(
    list(map(WRefs(1).add, [1, 2])),
    sorted(["bb", "a"], key=len),
    ap2(WRefs(7), 2, WRefs.add),
)
