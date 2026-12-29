from dataclasses import dataclass


@dataclass
class Shelf:
    first: str
    label: str = "none"

    def put(self, name: str) -> None:
        self.label = name


def pick(shelf: Shelf, first: bool) -> str:
    return shelf.first if first else shelf.label
