from typing import Protocol, Iterable, Sequence


class Log(Protocol):
    def __call__(self, text: str, *rest: int, level: int = 1) -> None: ...


def log(text: str, *rest: int, level: int = 1) -> None:
    print(text, rest, level)


def use(f: Log) -> None:
    f("u", 1, 2)
    f("v", level=3)


class Holder:
    def __init__(self, f: Log) -> None:
        self.f = f

    def run(self, g: Log) -> None:
        self.f("s", 4, level=5)
        g("g")


use(log)
use(f=log)
Holder(log).run(log)
Holder(f=log).run(g=log)


class M:
    def total(self, xs: Iterable[int]) -> int:
        return sum(xs)

    def count(self, xs: Sequence[str]) -> int:
        return len(xs)

    def quiet(self, *args) -> int:
        return 1

    def named(self, a: int, **kw) -> int:
        return a


t = (1, 2, 3)
m = M()
print(m.total(t), m.total({4}), m.total([]), m.count(("a",)), m.count([]), m.total(range(3)))
print(m.quiet(), m.named(1))


class C:
    def __enter__(self) -> "C":
        return self

    def __exit__(self, *args) -> None:
        print("bye")


with C():
    print("in")
