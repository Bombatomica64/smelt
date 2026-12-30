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
