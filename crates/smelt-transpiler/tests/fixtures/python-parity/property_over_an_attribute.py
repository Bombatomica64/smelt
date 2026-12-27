class Base:
    def __init__(self) -> None:
        self.size = 1

    def show(self) -> str:
        return f"size {self.size}"


class Given(Base):
    def __init__(self) -> None:
        self.kept = 5

    @property
    def size(self) -> int:
        return self.kept

    @size.setter
    def size(self, value: int) -> None:
        self.kept = value


def read(base: Base) -> int:
    return base.size


def store(base: Base) -> None:
    base.size = 9


given, base = Given(), Base()
print(given.size, read(given), given.show(), read(base))
store(given)
store(base)
print(given.kept, given.size, read(given), read(base))
