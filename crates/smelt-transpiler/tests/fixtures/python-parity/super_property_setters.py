from __future__ import annotations


class Step:
    def __init__(self, last: bool) -> None:
        self.last = last
        self.weight = 0

    @property
    def size(self) -> int | None:
        return None if self.last else self.weight

    @size.setter
    def size(self, value: int | None) -> None:
        self.weight = 0 if value is None else value * 2


class Doubled(Step):
    def twice(self) -> int:
        size = super().size
        return -1 if size is None else size * 2


def total(size: int | None) -> int:
    return -1 if size is None else size + 1


step = Step(False)
step.size = 4
print(total(step.size))
step.size = None
print(total(step.size), total(Step(True).size))
doubled = Doubled(False)
doubled.size = 5
print(doubled.twice(), Doubled(True).twice())
