from zoo import Animal, Bag, Cage, conv
from zoo import Bag as Sack
import deco
from deco import call, log, logged, retry, twice


class Dog(Animal):
    def __init__(self, name: str) -> None:
        self.name = name

    def say(self) -> str:
        return self.name + "!"


def cage(d: Dog) -> Cage[Dog]:
    return Cage(d)


def fill(s: Sack[int]) -> int:
    return s.extend((7, 8)).at(-1) + 1


c = Cage(Dog("rex"))
print(c.noise(), c.swap(cage(Dog("bo"))).name, cage(Dog("al")).noise())
b: Bag[int] = Bag()
print(
    b.extend([1]).extend({2}).extend(range(2)).items,
    b.at(0) + 1,
    b.at("q").upper(),
    fill(b),
)
print(conv(3) + "!", conv("abc") + 1)


@logged
def add(a: int, b: int = 2) -> int:
    return a + b


@retry(2)
def join(a: str, *, sep: str = "-") -> str:
    return a + sep


@twice
def inc(n: int) -> int:
    return n + 1


@deco.logged
def shown(x: float) -> str:
    return f"<{x}>"


print(add(1), add(1, b=5), join("x"), join("y", sep="+"), inc(5), shown(1.5))
print(call(add, 3), call(join, "z", sep="*"), log)
