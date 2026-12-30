"""A descriptor's fields hold what its constructor computed when the class was made."""


class Limit:
    """A number between two bounds."""

    def __init__(self, low: int, width: int, step: float, open: bool, unit: str) -> None:
        self.low = low
        self.high = low + width
        self.step = step / 2
        self.open = not open
        self.unit = unit.upper()

    def __get__(self, instance: "Dial", owner: "type[Dial]") -> str:
        bracket = ")" if self.open else "]"
        return f"[{self.low}, {self.high}{bracket} by {self.step} {self.unit}"


class Dial:
    """Two limits of one class, each with bounds of its own."""

    coarse = Limit(3, 40, 5.0, True, "mm")
    fine = Limit(-7, 2**70, -0.5, False, "µm")


dial = Dial()
print(dial.coarse)
print(dial.fine)
