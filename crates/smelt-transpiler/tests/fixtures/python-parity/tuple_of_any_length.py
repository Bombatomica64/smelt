# A tuple whose length only the run tells: *args and tuple[T, ...].
# operations on `*args` a list accepted
def f(*args: int) -> None:
    print(args, len(args), sum(args), max(args), sorted(args), list(args), set(args) == {1, 2, 3})
    for i, a in enumerate(args):
        print(i, a)
    a, *rest = args
    print(a, rest, args[-1], args[1:], args[::-1], 2 in args, bool(args), list(reversed(args)))
    b, c, d = args
    print(
        b, c, d, args == (1, 2, 3), args != (1,), [x * 2 for x in args], tuple(x * 2 for x in args)
    )
    ys = args
    print(ys, type(ys).__name__, isinstance(args, (list, tuple)), args is ys)
    print(*args)
    print(",".join(str(x) for x in args))
    print(str(args), repr(args), f"{args!r:>12}|")
    print(
        list(zip(args, "abc")),
        dict(enumerate(args)),
        any(args),
        all(args),
        args.count(2),
        args.index(3),
    )
    n: list[tuple[int, ...]] = [args]
    n.append((7, 8))
    n.append(tuple(sorted(args)))
    print(n, (7, 8) in n, n.index((7, 8)))
    st: set[tuple[int, ...]] = {args, (1, 2, 3), (4,)}
    print(len(st), (4,) in st, args in st)
    o: object = args
    print(o, isinstance(o, tuple), o == (1, 2, 3))
    m: dict[tuple[int, ...], str] = {args: "x"}
    m[(9,)] = "y"
    print(m.get((9,)), m, args in m)


f(1, 2, 3)


def none(*xs: str) -> tuple[str, ...]:
    if not xs:
        return ()
    return xs


print(none(), none("a"), none("a", "b") + ("c",))


def pick(t: tuple[int, ...] | None = None) -> int:
    if t is None:
        return -1
    return len(t)


print(pick(), pick((1, 2)), pick(()))


class C:
    def __init__(self, dims: tuple[int, ...]) -> None:
        self.dims = dims

    def area(self) -> int:
        out = 1
        for d in self.dims:
            out *= d
        return out


c = C((2, 3, 4))
print(c.dims, c.area(), c.dims[1], c.dims + (1,), c.dims == (2, 3, 4), len(c.dims))


def g(*args: object) -> str:
    return repr(args)


print(g(), g(1), g("a", 2.5, None, [1], (1, 2)))
try:
    print(c.dims[5])
except IndexError as e:
    print(e)
print(max((1, 2), (1, 3)), sorted([(2, 1), (1, 5)]))
xs: tuple[int, ...] = (1, 2, 3)
print(
    xs,
    len(xs),
    xs == (1, 2, 3),
    xs[0],
    xs[1:],
    xs + (4,),
    xs < (2,),
    isinstance(xs, tuple),
    isinstance(xs, list),
)
d = {xs: "a"}
print(d[(1, 2, 3)], hash(xs) == hash((1, 2, 3)), repr(xs), f"{xs}", xs * 2)
one: tuple[int, ...] = (1,)
print(one, tuple([1, 2]), type(xs).__name__)
