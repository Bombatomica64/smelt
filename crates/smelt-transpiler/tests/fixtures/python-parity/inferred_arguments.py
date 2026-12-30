def twice(value):
    return value + value


def decorate(value, suffix):
    return twice(value) + suffix


print(twice(21))
print(twice("ab"))
print(decorate(suffix="!", value="ok"))


def number(text: str | None) -> int:
    return int(text) if text not in (None, "") else 7


print(number(None), number(""), number("42"))


def scale(value, factor=2):
    return value * factor


def label(value, *, prefix=">"):
    return prefix + value


def identity(value=None):
    return value


def collect(value, items=[0]):
    items.append(value)
    return len(items)


LIMIT = 17


def bound(n, limit=LIMIT):
    return min(n, limit)


def shift(value, delta=-1):
    return value + delta


print(scale(12), scale(5, 3), scale("a"))
print(label("hello"), label(2, prefix=3))
print(identity(), identity(3))
print(collect(1), collect(2))
print(bound(23), shift(3))
