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
