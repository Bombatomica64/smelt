def twice(value):
    return value + value


def decorate(value, suffix):
    return twice(value) + suffix


print(twice(21))
print(twice("ab"))
print(decorate(suffix="!", value="ok"))
