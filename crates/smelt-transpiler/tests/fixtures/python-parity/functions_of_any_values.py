import operator
from operator import attrgetter, itemgetter


def column() -> int:
    return 1


class Row:
    def __init__(self, name: str) -> None:
        self.name = name


ops = {"add": lambda a, b: a + b, "sub": lambda a, b: a - b, "pow": operator.pow}
print(ops["add"](1, 2), ops["sub"](3, 1), ops["add"]("x", "y"), ops["pow"](2, 3))
for name, op in ops.items():
    print(name, op(5, 2))
steps = [lambda x: x + 1, lambda x: x * 2]
value = 3
for step in steps:
    value = step(value)
print(value)
rows = [(2, "b"), (1, "c"), (3, "a")]
key = itemgetter(column())
print(sorted(rows, key=key), key(rows[0]), max(rows, key=key))
named = attrgetter("name")
print([named(row) for row in (Row("r"), Row("s"))])
pair = (lambda: 1, lambda x: -x)
print(pair[0](), pair[1](4))
chosen = (lambda x: x + 1) if column() else (lambda x: x - 1)
print(chosen(1))
base = 10
shift = {"up": lambda x, by=base: x + by}
base = 20
print(shift["up"](1))
by_place = itemgetter(1)
print(by_place((1, 2)), sorted([(1, 2), (2, 1)], key=by_place))
