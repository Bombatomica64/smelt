from base import Base
from texts import whisper as say

LIMIT = 2


def label() -> str:
    return "b"


def max(one: int, other: int) -> int:
    return 0


class Sub(Base):
    pass


print(Sub.make().text, type(Sub.make()).__name__, label(), LIMIT, say("y"), Sub.tag())
print(Sub.size(), max(3, 4), len([1]))
made = Sub("q")
print(made.make().text, type(made.make()).__name__)
