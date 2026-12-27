from dataclasses import dataclass
from typing import ClassVar


# A dataclass that writes its own constructor.
@dataclass
class Own:
    low: int
    high: int = 5

    def __init__(self, text: str) -> None:
        self.low = len(text)
        self.high = self.low * 2


print(Own("abc"), Own("ab").high)


# One with defaults of its own, which are class attributes then.
def ready() -> list[int]:
    print("ready")
    return [1]


@dataclass
class Partly:
    name: str
    size: int = 7
    items: ClassVar[list[int]] = ready()

    def __init__(self, name: str) -> None:
        self.name = name
        self.extra = 3

    def text(self) -> str:
        return f"{self.name} {self.size} {self.extra}"


@dataclass
class Below(Partly):
    more: int = 1


class Changed(Own):
    def __init__(self) -> None:
        super().__init__("four")
        self.high += 1


part = Partly("p")
print(part, part.text(), part.items)
part.size = 8
print(part.text(), Partly("q").size)
print(Below("b", 2, 3), Below("c"), Changed())
