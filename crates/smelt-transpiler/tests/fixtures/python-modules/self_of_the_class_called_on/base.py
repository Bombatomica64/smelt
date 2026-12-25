from typing import Self


class Base:
    def __init__(self, n: int) -> None:
        self.n = n

    @classmethod
    def of(cls, n: int) -> Self:
        return cls(n)

    def bump(self) -> Self:
        self.n += 1
        return self
