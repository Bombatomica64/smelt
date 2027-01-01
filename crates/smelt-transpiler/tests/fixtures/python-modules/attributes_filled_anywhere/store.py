"""Classes whose attributes start with nothing but `None`."""


class Base:
    def __init__(self, names: list[str]) -> None:
        self.last = dict.fromkeys(names)
        self.hits = [None for _ in names]
        self.rows = {name: None for name in names}

    def one(self) -> None:
        self.last["a"] = 1


class Apart:
    """Another class with an attribute of the same name."""

    def __init__(self) -> None:
        self.last = dict.fromkeys(["z"])
