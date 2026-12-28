from dataclasses import dataclass
from typing import Protocol


class Source[T](Protocol):
    def get(self) -> T: ...


@dataclass
class Box[T]:
    item: T

    def get(self) -> T:
        return self.item


@dataclass
class Fixed:
    size: int

    def get(self) -> int:
        return self.size


def is_box(source: Source[int]) -> bool:
    return isinstance(source, Box)


def size(source: Source[int]) -> int:
    if isinstance(source, Fixed):
        return source.size
    return -source.get()


print(is_box(Box(1)), is_box(Fixed(2)))
print(size(Box(1)), size(Fixed(2)))
