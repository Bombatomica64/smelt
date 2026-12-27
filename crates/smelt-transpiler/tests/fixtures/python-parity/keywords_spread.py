# Keywords a call spreads, repeats or leaves to **kwargs.
def spread(a: int, b: int = 2, *args: int, c: int, d: int = 4, **kw: int) -> str:
    return f"{a} {b} {args} {c} {d} {kw}"


print(spread(1, c=3))
print(spread(1, 5, 6, 7, c=3, z=9))
print(spread(b=1, a=2, c=3))
xs = [1, 2, 3]
m = {"c": 5, "q": 6}
print(spread(0, **m))
print(spread(1, c=2, **{"r": 1}))


def pk(a: int, /, **kw: int) -> str:
    return f"{a} {kw}"


print(pk(1, a=2), pk(3, b=1))


def names(**kw: int) -> dict[str, int]:
    return kw


left = {"x": 1}
right = {"x": 2}
try:
    print(names(**left, **right))
except TypeError as e:
    print(e)
try:
    print(names(x=3, **left))
except TypeError as e:
    print(e)
print(names(y=3, **left), names(**{**left, **right}))
print(dict(x=1, y=2))
print(dict({"a": 1}, b=2))
print(dict(x=1, **{"y": 2}))
