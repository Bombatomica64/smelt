def seed() -> list[str]:
    print("seed")
    return ["s"]


class Base:
    def __init__(self, parts: list[str]) -> None:
        self.parts = parts

    @classmethod
    def make(cls, parts: list[str] = seed()) -> "Base":
        parts.append(cls.__name__)
        return cls(parts)

    @classmethod
    def chained(cls) -> "Base":
        made = cls.make()
        return made

    @classmethod
    def total(cls, one: int, two: int) -> int:
        return add(one, two) + cls.base()

    @classmethod
    def base(cls) -> int:
        return 1


def add(*numbers: int) -> int:
    return sum(numbers)


class Near(Base):
    pass


print(Near.make().parts)
