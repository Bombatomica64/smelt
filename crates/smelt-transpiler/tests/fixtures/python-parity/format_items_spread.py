xs = ["a", "b"]
print("{}-{}".format(*xs))
print("{0}{1}{0}".format(*xs))
ns = (1, 2)
print("{}+{}".format(*ns))
print("{} {}".format("x", *["y"]))
print("{a}{b}".format(**{"a": 1, "b": 2}))
d = {"a": "q", "b": "r"}
print("{a}{b}".format(**d))
try:
    print("{} {} {}".format(*xs))
except IndexError as e:
    print("IndexError", e)
try:
    print("{a}{c}".format(**d))
except KeyError as e:
    print("KeyError", e)
try:
    print("{a}".format(a=1, **{"b": 2}, **{"a": 2}))
except TypeError as e:
    print("TypeError", e)
print("{0:>4}|{1!r}|{k:05.1f}".format(7, *xs, k=2.5))
print("{a}{b}{z}".format(z=1, **d))
e1 = {"p": 1}
e2 = {"q": 2}
print("{q}{p}".format(**e1, **e2))


def noisy(n: int) -> list[int]:
    print("noisy", n)
    return [n, n + 1]


print("{2} {0}".format(*noisy(1), *noisy(5)))
