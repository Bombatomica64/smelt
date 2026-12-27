"""What the members of a generic class hold and make."""

from typing import Callable, Generic, TypeVar

T = TypeVar("T")
U = TypeVar("U")
K = TypeVar("K")
V = TypeVar("V")


class Cell(Generic[T]):
    value: T
    reads: int = 0

    def put(self, value: T) -> None:
        self.value = value

    def get(self) -> T:
        self.reads += 1
        return self.value


class Seq(Generic[T]):
    def __init__(self, items: list[T]) -> None:
        self.items = items

    @classmethod
    def empty(cls) -> "Seq[T]":
        return cls([])

    @classmethod
    def of(cls, item: T) -> "Seq[T]":
        return cls([item])

    @staticmethod
    def join(left: "Seq[T]", right: "Seq[T]") -> "Seq[T]":
        return Seq(left.items + right.items)

    def map(self, change: Callable[[T], U]) -> "Seq[U]":
        return Seq([change(item) for item in self.items])

    def head(self) -> "Seq[T]":
        return Seq.of(self.items[0]) if self.items else Seq.empty()

    def cleared(self) -> "Seq[T]":
        return Seq.empty()


class Numbers(Seq[int]):
    pass


class Index(Generic[K, V]):
    def __init__(self, start: dict[K, V]) -> None:
        self.entries = start

    def add(self, key: K, value: V) -> None:
        self.entries[key] = value

    def drop(self, key: K) -> None:
        del self.entries[key]

    def find(self, key: K) -> V | None:
        return self.entries.get(key)

    def has(self, key: K) -> bool:
        return key in self.entries


class Grid(Generic[K, V]):
    def __init__(self, cells: dict[tuple[K, K], V]) -> None:
        self.cells = cells

    def at(self, row: K, column: K) -> V | None:
        return self.cells.get((row, column))


def twice(item: T) -> Seq[T]:
    return Seq.join(Seq.of(item), Seq.of(item))


def store(entries: dict[K, V], key: K, value: V) -> dict[K, V]:
    entries[key] = value
    return entries


def keys(entries: dict[K, V]) -> list[K]:
    return [key for key in entries]


def text(n: int) -> str:
    return "n" + str(n)


# An attribute with no value yet, one the class gives, and `None` as a value.
numbers: Cell[int] = Cell()
try:
    print(numbers.get())
except AttributeError as error:
    print(error)
numbers.put(3)
print(numbers.get() + 1, numbers.reads)
maybe: Cell[int | None] = Cell()
maybe.put(None)
print(maybe.get(), maybe.reads, Cell[str]().reads)

# Methods that make an instance: the slot or the arguments say of what.
none: Seq[int] = Seq.empty()
none.items.append(3)
print(none.items[0] + 1, none.head().items, none.cleared().items)
print(
    Seq.join(Seq.of(1), Seq.of(2)).items,
    twice("q").items,
    Seq.of(1.5).head().items[0] * 2,
)
print(Numbers([4]).map(text).items, Numbers([4]).head().items[0] + 1)

# A dict keyed by a type parameter is the dict it was given.
given = {"a": 1}
index = Index(given)
index.add("b", 2)
print(given, index.entries is given, index.find("b"), index.find("z"), index.has("a"))
index.drop("a")
print(given, index.entries)
places: dict[tuple[int, int], str] = {(1, 2): "x"}
grid = Grid(places)
places[(3, 4)] = "y"
print(grid.at(3, 4), grid.at(4, 3), grid.cells)
names = {1: "one"}
print(store(names, 2, "two") is names, keys(names)[1] + 1, keys(given))
