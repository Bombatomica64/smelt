# A field is used where it is, unless something may change it first.


class Mark:
    def __init__(self, owner: "Store", n: int) -> None:
        self.owner = owner
        self.n = n

    def __eq__(self, other: object) -> bool:
        self.owner.marks = []
        self.owner.asked += 1
        return isinstance(other, Mark) and self.n == other.n

    def __hash__(self) -> int:
        return self.n


class Store:
    def __init__(self) -> None:
        self.items: list[int] = []
        self.marks: list[Mark] = []
        self.kids: list["Store"] = []
        self.names: dict[str, int] = {}
        self.asked = 0

    def refill(self) -> int:
        self.items = [10, 20]
        return 3

    def add(self, x: int) -> None:
        self.items.append(x)

    def add_refill(self) -> None:
        self.items.append(self.refill())

    def adopt(self) -> None:
        self.kids.append(self)

    def last(self) -> int:
        return self.items[-1]


def holds(store: Store, mark: Mark) -> bool:
    return mark in store.marks


store = Store()
store.add(1)
store.add(2)
print(store.last(), len(store.items), 2 in store.items, store.items.pop())
store.add_refill()
print(store.items)
store.items[0] += 5
print(store.items[0], store.items.pop(0), store.items)
store.adopt()
print(len(store.kids), store.kids[0] is store)
store.marks.append(Mark(store, 1))
store.marks.append(Mark(store, 2))
print(holds(store, Mark(store, 2)), store.asked, len(store.marks))
store.names["a"] = 1
print("a" in store.names, store.names.get("b"), store.names["a"])
try:
    Store().items.pop()
except IndexError as error:
    print("empty", error)
