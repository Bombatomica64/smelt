import actions
from actions import negate as reverse


def increment(value: int):
    return value + 1


def apply(value: int, transform=increment) -> int:
    return transform(value)


def adjust(value: int, *, transform=reverse) -> int:
    return transform(value)


class Worker:
    def __init__(self, transform=actions.double):
        self.transform = transform

    def run(self, value: int) -> int:
        return self.transform(value)


print(apply(5), apply(5, reverse))
print(adjust(7), adjust(7, transform=increment))
print(Worker().run(9), Worker(reverse).run(9))


class Counter:
    def __init__(self, change=actions.add):
        self.change = change

    def run(self, value: int) -> int:
        return self.change(value=value, step=2) + self.change(step=1)


print(Counter().run(8), Counter(actions.subtract).run(8))


def renamed(a: int = 1, b: int = 2) -> int:
    return a * b


try:
    print(Counter(renamed).run(8))
except TypeError:
    print("unexpected keyword")


def scale(value, factor=3):
    return value * factor


class Multiplier:
    def __init__(self, factor: int, transform=scale):
        self.factor, self.transform = factor, transform

    def apply(self, value: int) -> int:
        return self.transform(value, factor=self.factor) + self.transform(value)


print(Multiplier(2).apply(4))
