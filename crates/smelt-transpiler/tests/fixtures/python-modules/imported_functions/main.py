import lib
from lib import Animal, count, firsts, make, noise, pick, shout, total
from lib import twice as double
from lib_value import Boom, Point, best, check, rows, spread


STEP = 1000


def step() -> int:
    return 5


class Dog(Animal):
    def __init__(self) -> None:
        self.name = "rex"

    def say(self) -> str:
        return "woof"

    def shout(self) -> str:
        return "WOOF"


print(
    total([1, 2]), total((1, 2)), total({3}), total(x for x in [4, 5]), total(range(3))
)
print(
    firsts({(1, 2)}),
    firsts([(3, 4)]),
    count({"a": [1, 2], "b": [3]}),
    count({"a": (1, 2)}),
)
print(double(2), double(1.5), lib.twice(4))
d, s = noise(Dog())
print(d.name, s, shout(Dog()).name, len(make(Dog, 2)), make(Dog, 1)[0].name)
print(pick([1, 2, 3], 1), pick(("a", "b"), lambda t: t > "a"), lib.total((7,)), step())


class Half:
    def __init__(self, k: float) -> None:
        self.k = k

    def score(self, n: int) -> float:
        return n * self.k


print(
    spread((Point(1, 2), Point(3, 4))),
    spread([Point(1, 2)], lambda p: p.y),
    rows(((1, 2), (3, 4)))[0].cells,
)
b = best((Half(1.5), Half(2.5)), 2)
print(b.k if b is not None else None)
try:
    print(check((1, 2)), check({-1}))
except Boom as e:
    print("boom", e)
