"""Lambdas in a tuple, a list or a dictionary that says nothing of their types."""

pair = (lambda x: x + 1, lambda x: x * 2)
print(pair[0](3), pair[1](4))
for act in pair:
    print(act(5))

rules = [("double", lambda x: x * 2), ("next", lambda x: x + 1)]
for name, rule in rules:
    print(name, rule(4))

table = {"join": lambda a, b: a + b, "first": lambda a, b: a}
for name, rule in table.items():
    print(name, rule("x", "y"), rule(1, 2))


def applied(value: int) -> list[object]:
    steps = [lambda n: n - 1, lambda n: n * n, lambda n: str(n)]
    return [step(value) for step in steps]


print(applied(-3))


def checks(word: str) -> list[str]:
    return [name for name, test in (("short", lambda w: len(w) < 4), ("upper", lambda w: w == w.upper())) if test(word)]


print(checks("ABC"), checks("longer"), checks("abc"))
