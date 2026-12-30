from enum import StrEnum


class Color(StrEnum):
    RED = "red"


class Shelf:
    def __init__(self, first: str) -> None:
        self.names = [first]


class Rack:
    def __init__(self, first: str) -> None:
        self.names: list[str] = [first]


class Box:
    def __init__(self, first: str) -> None:
        self.names = [first]
        print(self.names)


class Plain:
    def __init__(self, first: str) -> None:
        self.first = first


print(Shelf(Color.RED).names)
print(Rack(Color.RED).names)
Box(Color.RED)
print([Plain(Color.RED).first])
