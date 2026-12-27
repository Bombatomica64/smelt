from typing import Any


class Holder:
    def __init__(self) -> None:
        self.best: int | None = 3
        self.names: list[str] | None = ["a", "b"]

    def take(self, count: int) -> int:
        return count

    def append(self, value: int) -> None:
        self.best = None
        self.names = None

    def __contains__(self, value: object) -> bool:
        self.best = None
        self.names = None
        return True

    def __iter__(self) -> "Holder":
        self.best = None
        self.names = None
        return self

    def __next__(self) -> int:
        raise StopIteration

    def __add__(self, other: int) -> int:
        self.best = None
        self.names = None
        return other

    def __getitem__(self, index: int) -> int:
        self.best = None
        self.names = None
        return index


def described(value: int | None) -> str:
    return "none" if value is None else f"number {value + 1}"


def appended(h: Holder, a: Any) -> None:
    if h.best is not None:
        print(described(h.best), a.take(2))
        a.append(1)
        print(described(h.best))


def asked(h: Holder, a: Any) -> None:
    if h.best is not None:
        print(1 in a, described(h.best))


def walked(h: Holder, a: Any) -> None:
    if h.best is not None:
        for item in a:
            print(item)
        print(described(h.best))


def added(h: Holder, a: Any) -> None:
    if h.best is not None:
        print(a + 1, described(h.best))


def read(h: Holder, a: Any) -> None:
    if h.best is not None:
        print(a[4], described(h.best))


def listed(h: Holder, a: Any) -> None:
    if h.best is not None:
        print([item for item in a], described(h.best))


def summed(h: Holder, a: Any) -> None:
    items: list[Any] = [1]
    if h.best is not None:
        print(sum(items, a), described(h.best))


def after_call(h: Holder, a: Any) -> int:
    if h.names is None:
        return 0
    a.append(1)
    return len(h.names)


def after_in(h: Holder, a: Any) -> int:
    if h.names is None:
        return 0
    print(1 in a)
    return len(h.names)


def after_loop(h: Holder, a: Any) -> int:
    if h.names is None:
        return 0
    print([item for item in a])
    return len(h.names)


def after_sum(h: Holder, a: Any) -> int:
    if h.names is None:
        return 0
    items: list[Any] = [1]
    print(sum(items, a))
    return len(h.names)


for use in (appended, asked, walked, added, read, listed, summed):
    one = Holder()
    use(one, one)
for need in (after_call, after_in, after_loop, after_sum):
    two = Holder()
    try:
        print(need(two, two))
    except TypeError as error:
        print(error)
