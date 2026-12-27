class Seq[T]:
    def __init__(self, items: list[T]) -> None:
        self.items = items

    @classmethod
    def of(cls, x: T) -> "Seq[T]":
        return cls([x])

    @classmethod
    def pair(cls, x: T, y: T) -> list[T]:
        return cls([x, y]).items
