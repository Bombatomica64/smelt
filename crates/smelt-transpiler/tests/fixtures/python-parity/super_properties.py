class Base:
    def __init__(self) -> None:
        self.raw = 1

    @property
    def label(self) -> str:
        return "base"

    @property
    def size(self) -> int:
        return self.raw

    @size.setter
    def size(self, value: int) -> None:
        self.raw = value * 2

    def run(self, k: int) -> int:
        return self.raw * k


class Sub(Base):
    @property
    def label(self) -> str:
        return "sub+" + super().label

    def run(self, k: int) -> int:
        return super().run(k) + 1

    def twice(self) -> int:
        return super().size * 2


class Deep(Sub):
    @property
    def label(self) -> str:
        return "deep+" + super().label

    def run(self, k: int) -> int:
        return super().run(k + 1) + 10


print(Sub().label, Deep().label, Base().label)
print(Sub().run(3), Deep().run(3), Deep().twice())
items: list[Base] = [Base(), Sub(), Deep()]
print([x.label for x in items])
