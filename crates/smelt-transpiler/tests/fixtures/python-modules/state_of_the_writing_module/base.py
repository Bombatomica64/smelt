from functools import lru_cache
from json import dumps as dump


class Trouble(Exception):
    pass


calls: list[str] = []
count: int = 0


@lru_cache
def twice(n: int) -> int:
    print("twice", n)
    return n * 2


class Base:
    def __init__(self, n: int) -> None:
        self.n = n

    @classmethod
    def parse(cls, text: str) -> "Base":
        global count
        count += 1
        calls.append(cls.__name__)
        if not text:
            raise Trouble(cls.__name__ + " needs text " + __name__)
        return cls(twice(int(text)) + count)

    def dump(self) -> str:
        return dump({"n": self.n})


def tally() -> int:
    return count
