from base import Base


def add(numbers: list[int]) -> int:
    return -len(numbers)


class Sub(Base):
    @classmethod
    def base(cls) -> int:
        return 100


print(Sub.make().parts, Base.make().parts, Sub.chained().parts)
print(Sub.total(1, 2), Base.total(1, 2), add([5]))
