from collections.abc import Sequence
from texts import shout as say

LIMIT = 1


def label() -> str:
    return "a"


def len(items: Sequence[int]) -> int:
    return 100


class Base:
    def __init__(self, text: str) -> None:
        self.text = text

    @classmethod
    def make(cls) -> "Base":
        return cls(label() + str(LIMIT) + say("x") + str(len([1, 2])))

    @classmethod
    def size(cls) -> int:
        return max(3, 4)

    @staticmethod
    def tag() -> str:
        return label()
