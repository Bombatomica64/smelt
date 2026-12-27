# tt spread
def add(a: int, b: str) -> str:
    return b * a


def pair() -> tuple[int, str]:
    print("made")
    return (3, "q")


t_tt_spread = (2, "x")
print(add(*t_tt_spread))
print(add(*pair()))
u_tt_spread = (4,)
print(add(*u_tt_spread, "z"))
print(add(5, *("w",)))


# tt display
t_tt_display = (2, "x")
print((*t_tt_display, 1.5))
print((0, *t_tt_display))
u_tt_display: tuple[int, int, str] = (0, *t_tt_display)
print(u_tt_display, len(u_tt_display))


def make() -> tuple[int, str]:
    print("made")
    return (3, "q")


print((*make(), *t_tt_display))


# tt slice
t_tt_slice = (1, "a", 2.5)
print(
    t_tt_slice[1:],
    t_tt_slice[:1],
    t_tt_slice[:],
    t_tt_slice[-1],
    t_tt_slice[:-1],
    t_tt_slice[::2],
    t_tt_slice[5:],
)
u_tt_slice: tuple[str, float] = t_tt_slice[1:]
print(u_tt_slice[0])
a, *b = t_tt_slice
print(a, b)


# tt iter
t_tt_iter = (1, "a", 2.5)
for x in t_tt_iter:
    print(x)
print(len(t_tt_iter), [str(x) for x in t_tt_iter], list(t_tt_iter))
print(t_tt_iter == (1, "a", 2.5))


# ty3
def f(*a: int) -> None:
    for i, x in enumerate(a):
        print(i, x)


def g(a: tuple[()]) -> None:
    for i, x in enumerate(a):
        print(i, x)
    for y in a:
        print(y)


f(1)
g(())
