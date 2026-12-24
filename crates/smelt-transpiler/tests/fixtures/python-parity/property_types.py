from __future__ import annotations


class Stop:
    def __init__(self, name: str) -> None:
        self.name = name


class Step:
    def __init__(self, name: str, last: bool) -> None:
        self.name = name
        self.last = last
        self.weight = 0

    @property
    def after(self) -> Step | Stop | None:
        if self.last:
            return None
        return Stop(self.name + "!") if self.name == "end" else Step("end", False)

    @property
    def names(self) -> dict[str, list[int]]:
        return {self.name: [1, 2]}

    @property
    def size(self) -> int | None:
        return None if self.last else self.weight

    @size.setter
    def size(self, value: int | None) -> None:
        self.weight = 0 if value is None else value * 2


def shown(held: Step | Stop | None) -> str:
    return "none" if held is None else held.name


def total(size: int | None) -> int:
    return -1 if size is None else size + 1


step = Step("start", False)
print(shown(step.after), shown(Step("end", False).after), shown(Step("x", True).after))
print(step.names["start"][1], total(step.size), total(Step("x", True).size))
step.size = 4
print(total(step.size))
step.size = None
print(total(step.size))
