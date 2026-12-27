from use import Tally, run


class Box:
    def __init__(self, tally: Tally) -> None:
        self.tally = tally

    def measure(self, factor: int) -> int:
        self.tally.last = None
        return factor * 10


tally = Tally()
run(Box(tally), tally)
