# A field is used where it is, unless something may change it first.


class Store:
    def __init__(self) -> None:
        self.items: list[int] = []
        self.kids: list["Store"] = []
        self.names: dict[str, int] = {}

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
store.names["a"] = 1
print("a" in store.names, store.names.get("b"), store.names["a"])
try:
    Store().items.pop()
except IndexError as error:
    print("empty", error)


class Row:
    def __init__(self) -> None:
        self.cells: list[int] = [1, 2]

    def twice(self) -> list[int]:
        return self.cells * 2


row = Row()
print(row.twice(), row.cells * 0, row.cells)
