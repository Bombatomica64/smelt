type Plain = None | int | str | list[int] | dict[str, int]


def copy(value: Plain) -> Plain:
    if isinstance(value, list):
        return [item for item in value]
    if isinstance(value, dict):
        return {key: item for key, item in value.items()}
    return value


def number(value: int | None) -> float:
    if value is None:
        return 0
    return value


a: Plain = [1]
b = copy(a)
c = b
print(a is b, b is c, a == b, a is not b)
d: Plain = {"a": 1}
print(copy(d) is d, copy(d) == d, number(3))
e: Plain = None
f: int | None = None
print(e is a, e is e, a is e, e is not a, copy(e) is e, [a, e][1] is e)
g = [1]
h: list[int] | None = g
i: Plain = g
print(i is g, i is h, h is i, a is h, copy(3) is a)
