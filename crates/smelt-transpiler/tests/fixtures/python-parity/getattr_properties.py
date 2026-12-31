class Entry:
    def __init__(self, value: int) -> None:
        self.value = value

    @property
    def missing(self) -> int:
        raise AttributeError("empty")

    @property
    def broken(self) -> int:
        raise ValueError("broken")


def fallback() -> int:
    print("default")
    return 17


entry = Entry(42)
print(getattr(entry, "value"))
print(getattr(entry, "value", fallback()))
print(getattr(entry, "missing", 99))
try:
    print(getattr(entry, "broken", 99))
except ValueError:
    print("propagated")
