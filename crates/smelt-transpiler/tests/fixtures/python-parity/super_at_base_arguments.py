from collections.abc import Callable


class Stack[T]:
    def __init__(self, items: list[T]) -> None:
        self.items = items

    @property
    def first(self) -> T:
        return self.items[0]

    def top(self) -> T:
        return self.items[-1]

    def put(self, item: T, copies: int = 1) -> int:
        for _ in range(copies):
            self.items.append(item)
        return len(self.items)

    def pairs(self) -> list[tuple[T, int]]:
        return [(item, at) for at, item in enumerate(self.items)]

    def find(self, wanted: T) -> T | None:
        return wanted if wanted in self.items else None

    def paired[U](self, other: U) -> tuple[T, U]:
        return (self.items[-1], other)

    def each[U](self, change: Callable[[T], U]) -> list[U]:
        return [change(item) for item in self.items]


class Ints(Stack[int]):
    @property
    def first(self) -> int:
        return super().first + 100

    def top(self) -> int:
        return super().top() * 10

    def put(self, item: int, copies: int = 1) -> int:
        return super().put(item + 1, copies=copies + 1)

    def total(self) -> int:
        return sum(item * at for item, at in super().pairs())

    def find(self, wanted: int) -> int | None:
        found = super().find(wanted)
        return None if found is None else found + 1

    def named(self) -> str:
        number, name = super().paired("n")
        return f"{name}{number + 1}"

    def halves(self) -> list[float]:
        return [half + 0.5 for half in super().each(lambda item: item / 2)]


class Row[T]:
    def __init__(self, items: list[T]) -> None:
        self.items = items

    def top(self) -> T:
        return self.items[-1]

    def put(self, item: T, copies: int = 1) -> int:
        for _ in range(copies):
            self.items.append(item)
        return len(self.items)


class Rows[K](Row[list[K]]):
    def width(self) -> int:
        return len(super().top())

    def top(self) -> list[K]:
        return super().top() + super().top()


class Names(Rows[str]):
    def top(self) -> list[str]:
        return [name.upper() for name in super().top()]


ints = Ints([1, 2])
print(ints.first, ints.top(), ints.put(5), ints.items)
print(ints.total(), ints.find(6), ints.find(9), ints.named(), ints.halves())
names = Names([["a"], ["b", "c"]])
print(names.top(), names.width(), names.put(["d"]), names.items)
floats: Stack[int] = ints
print(floats.top(), floats.first)
