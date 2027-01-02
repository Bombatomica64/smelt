from collections.abc import Iterator


class Countdown:
    def __init__(self, start: int) -> None:
        self.left = start

    def __iter__(self) -> "Countdown":
        return self

    def __next__(self) -> int:
        if self.left == 0:
            raise StopIteration
        self.left -= 1
        return self.left


def numbers() -> Iterator[int]:
    yield 1
    yield 2


def words() -> Iterator[str]:
    yield "x"


def noted(value: str) -> str:
    print("default", value)
    return value


def walk(which: bool) -> None:
    it = numbers() if which else words()
    print(next(it))
    print(next(it, None))
    print(next(it, noted("end")))
    try:
        print(next(it))
    except StopIteration:
        print("over")


walk(True)
walk(False)
for start in (1, 0):
    steps = Countdown(start) if start else words()
    print(next(steps, "none"), next(steps, "none"))
