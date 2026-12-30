from dataclasses import dataclass, field


@dataclass
class Shelf:
    first: str
    label: str = "none"
    names: list[str] = field(default_factory=list)

    def put(self, name: str) -> None:
        self.label = name
        self.names.append(name)


def pick(shelf: Shelf, first: bool) -> str:
    return shelf.first if first else shelf.label
