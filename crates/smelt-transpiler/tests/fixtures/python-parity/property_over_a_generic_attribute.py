from typing import Generic, TypeVar

T = TypeVar("T")


class Box(Generic[T]):
    def __init__(self, item: T) -> None:
        self.item = item

    def twice(self) -> list[T]:
        return [self.item, self.item]


class Words(Box[str]):
    kept: str

    @property
    def item(self) -> str:
        return self.kept.upper()

    @item.setter
    def item(self, value: str) -> None:
        self.kept = value


def items(box: Box[str]) -> str:
    box.item = box.item + "!"
    return ",".join(box.twice())


print(items(Box("a")), items(Words("b")), Words("c").twice(), Box(3).twice())
