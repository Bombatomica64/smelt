from levels import Level, top
from store import Store


def named(n: int) -> str:
    return n.name if isinstance(n, Level) else str(n)


items: list[int] = [Level.LOW, 2]
store = Store(items)
store.add(Level.HIGH)
store.register("top", top)
store.register("nine", lambda: 9)
print(items, store.items is items, [named(n) for n in store.items])
print(store.made(), store.items[0] is Level.LOW, store.items == [1, 2, 3])
