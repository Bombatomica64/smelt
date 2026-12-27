from base import Base


class Sub(Base):
    class Part:
        def __init__(self) -> None:
            self.n = 9

    def double(self) -> int:
        return self.n * 2


print(Sub.of(2).bump().double(), Base.of(1).bump().n, Sub.Part().n)
