from collections.abc import Callable


class Store:
    def __init__(self, items: list[int]) -> None:
        self.items = items
        self.makers: dict[str, Callable[[], int]] = {}

    def add(self, item: int) -> None:
        self.items.append(item)

    def register(self, name: str, make: Callable[[], int]) -> None:
        self.makers[name] = make

    def made(self) -> list[int]:
        return [make() for make in self.makers.values()]
