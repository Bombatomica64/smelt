from typing import Any


class Tally:
    def __init__(self) -> None:
        self.last: int | None = 1


def run(a: Any, tally: Tally) -> None:
    if tally.last is not None:
        print(a.measure(2), a.measure(factor=3))
        print("none" if tally.last is None else f"last {tally.last}")
    try:
        a.measure(1, scale=2)
    except TypeError as error:
        print("TypeError", error)
