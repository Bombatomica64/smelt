class Double:
    def twice(self, value):
        return value + value


d = Double()
print(d.twice(3), d.twice("ha"))


class Scale:
    def __init__(self, factor: int) -> None:
        self.factor = factor

    def apply(self, value, extra=1):
        return value * self.factor + extra

    def run(self, n: int) -> int:
        return self.apply(n, extra=2)


s = Scale(3)
print(s.apply(4), s.run(2))


class Formatter:
    def text(self, value):
        return str(value)


def show(formatter, n):
    return formatter.text(n)


print(show(Formatter(), 7))


class Accumulator:
    def __init__(self) -> None:
        self.count = 0

    def add(self, amount):
        self.count += amount


a = Accumulator()
a.add(5)
print(a.count)
