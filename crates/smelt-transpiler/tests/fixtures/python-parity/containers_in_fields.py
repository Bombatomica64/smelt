class Entry:
    def __init__(self, value: int):
        self.value = value


class Cache:
    def __init__(self):
        self.rows, self.history = {}, []
        self.visited = set()
        self.entries = {}
        self.events = {}

    def add(self, key: str, count: int) -> None:
        entry = self.entries[key] = Entry(count)
        self.rows[key] = entry.value
        self.history.append(key)
        self.visited.add(count)
        self.events[key] = (count, key)

    def event(self, key: str) -> tuple[int, str]:
        return self.events[key]

    def get(self, key: str) -> int:
        return self.rows.get(key, 0)

    def lookup(self, key: str) -> int:
        return self.entries[key].value

    def latest(self) -> str:
        return self.history[-1]

    def seen(self, count: int) -> bool:
        return count in self.visited


cache = Cache()
cache.add("a", 3)
cache.add("b", 7)
print(cache.event("a"))
print(cache.lookup("b"), cache.get("a"), cache.get("z"), cache.latest(), cache.seen(7), cache.seen(5))


class Settings:
    def __init__(self, values: dict[str, int] | None = None):
        self.values = values or {}

    def record(self, key: str, value: int) -> None:
        self.values[key] = value

    def get(self, key: str) -> int:
        return self.values.get(key, 0)


empty: dict[str, int] = {}
initial = {"a": 1}
first = Settings(empty)
second = Settings(initial)
first.record("b", 2)
second.record("b", 3)
print(first.get("b"), second.get("a"), Settings().get("b"))
print(empty, initial)
