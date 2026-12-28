# print(*xs) and a, b = xs, where only the run tells how many there are.
import sys


def f(args: list[int], *more: str) -> None:
    print(*args)
    print("a", *args, *more, 2.5, sep="-", end="!\n")
    print(*more, sep=None)


f([1, 2], "x", "y")
f([])
t = (1, "b", None)
print(*t)
print(*[1, 2])
print(*(i * 2 for i in range(3)), sep=",")
print(*"abc")
print(*{"k": 1})
s = ", "
print(*[[1], [2]], sep=s, file=sys.stdout)


def pair(*args: int) -> int:
    a, b = args
    return a * 10 + b


print(pair(1, 2))
for bad in [[1], [1, 2, 3], []]:
    try:
        print(pair(*bad))
    except ValueError as e:
        print(e)


def g(xs: list[list[str]]) -> str:
    (a, b), [c] = xs
    a, c = [c, a]
    return a + b + c


print(g([["x", "y"], ["z"]]))
try:
    g([["x"], ["z"]])
except ValueError as e:
    print(e)
p, (q, r) = 1, [2, 3]
print(p, q, r)
d = [0, 0]
d[0], d[1] = [5, 6]
print(d)
