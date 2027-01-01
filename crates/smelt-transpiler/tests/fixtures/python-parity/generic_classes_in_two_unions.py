from typing import Generic, TypeVar

T = TypeVar("T")


class Box(Generic[T]):
    def __init__(self, n: T) -> None:
        self.n = n

    def __eq__(self, other: object) -> bool:
        return isinstance(other, Box) and self.n == other.n


def held(x: Box[int] | int, y: Box[str] | str) -> bool:
    return x == y


def nums(x: Box[int] | int, y: Box[float] | str) -> bool:
    return x == y


print(
    held(Box(1), Box("a")), nums(Box(1), Box(1.0)), nums(1, Box(1.0)), nums(Box(1), "a")
)
