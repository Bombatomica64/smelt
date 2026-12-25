from dataclasses import dataclass


def _hidden() -> str:
    return "hidden"


@dataclass
class Part:
    n: int


class Base:
    def __init__(self) -> None:
        self.part = Part(0)

    @classmethod
    def make(cls, n: int) -> "Base":
        made = cls()
        made.part = Part(n)
        print(_hidden(), cls.__name__)
        return made

    def twin(self) -> "Base":
        return self.make(self.part.n + 1)
