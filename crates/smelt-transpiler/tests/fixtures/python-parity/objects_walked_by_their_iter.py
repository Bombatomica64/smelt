from abc import ABC, abstractmethod
from collections.abc import Generator, Iterator
from dataclasses import dataclass, field


class Countdown:
    def __init__(self, start: int) -> None:
        self.left = start

    def __iter__(self) -> "Countdown":
        return self

    def __next__(self) -> int:
        if self.left == 0:
            raise StopIteration
        self.left -= 1
        return self.left


class Steps:
    def __init__(self, count: int) -> None:
        self.count = count

    def __iter__(self) -> Countdown:
        return Countdown(self.count)


class Shape(ABC):
    @abstractmethod
    def corners(self) -> Iterator[str]: ...

    def named(self) -> Iterator[str]:
        for corner in self.corners():
            yield f"<{corner}>"


class Square(Shape):
    def corners(self) -> Iterator[str]:
        yield "a"
        yield "b"


class Cube(Square):
    def corners(self) -> Iterator[str]:
        yield from super().corners()
        yield "c"


@dataclass
class Tree[T]:
    value: T
    kids: "list[Tree[T]]" = field(default_factory=list)

    def __iter__(self) -> Iterator[T]:
        yield self.value
        for kid in self.kids:
            yield from kid

    def deep(self, level: int = 0) -> Iterator[tuple[int, T]]:
        yield level, self.value
        for kid in self.kids:
            yield from kid.deep(level + 1)


class Account:
    def __init__(self) -> None:
        self.total = 0
        self.log: list[str] = []

    def running(self) -> Generator[int, int, str]:
        try:
            while self.total < 10:
                given = yield self.total
                self.total += given
            return "full"
        finally:
            self.log.append("closed")

    @staticmethod
    def powers(base: int) -> Iterator[int]:
        value = 1
        while True:
            yield value
            value *= base

    @classmethod
    def names(cls) -> Iterator[str]:
        yield cls.__name__
        yield "end"


def main() -> None:
    print(
        list(Countdown(3)),
        sum(Countdown(4)),
        max(Steps(3)),
        sorted(Steps(3)),
        [n * 2 for n in Steps(3)],
    )
    print(
        1 in Steps(3),
        9 in Steps(3),
        sorted(set(Steps(2))),
        tuple(Steps(2)),
        dict(zip(Steps(2), "ab")),
    )
    first, second = Steps(2)
    print(
        first,
        second,
        list(enumerate(Steps(2))),
        any(n > 1 for n in Steps(3)),
        [*Steps(2), 9],
    )
    partly = Countdown(4)
    print(2 in partly, list(partly), partly.left)
    for shape in (Square(), Cube()):
        print(list(shape.corners()), list(shape.named()), "<b>" in shape.named())
    tree = Tree(1, [Tree(2), Tree(3, [Tree(4)])])
    print(
        list(tree),
        list(tree.deep()),
        sum(tree),
        3 in tree,
        7 in tree,
        max(Tree("a", [Tree("z")])),
    )
    account = Account()
    steps = account.running()
    print(next(steps), steps.send(4), account.total)
    try:
        steps.send(8)
    except StopIteration as stop:
        print(stop.value, account.log)
    print(
        [p for p, _ in zip(Account.powers(2), range(5))],
        8 in Account.powers(2),
        any(p > 50 for p in Account.powers(3)),
    )
    print(
        list(Account.names()),
        next(Account().running()),
        next((n for n in Steps(5) if n < 3), -1),
    )
    numbers = (n for n in [1, 2, 3, 4])
    print(2 in numbers, list(numbers))
    it = iter(Steps(2))
    print(next(it), next(it), next(it, None))


main()
