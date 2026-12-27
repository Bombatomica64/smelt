"""Attributes only a property setter or a method stores."""


class Box:
    def __init__(self, size: int) -> None:
        self.size = size

    @property
    def size(self) -> int:
        return self._size

    @size.setter
    def size(self, value: int) -> None:
        if value < 0:
            raise ValueError("negative")
        self._size = value


class Tall(Box):
    def grow(self) -> None:
        self.size += 1
        self._size += 1


b = Box(3)
b.size = 4
print(b.size, b._size)
t = Tall(1)
t.grow()
print(t.size)
try:
    b.size = -1
except ValueError as error:
    print(error)


class Late:
    @property
    def name(self) -> str:
        return self._name

    @name.setter
    def name(self, value: str) -> None:
        self._name = value

    def start(self) -> None:
        self.count = 1


late = Late()
try:
    print(late.name)
except AttributeError as error:
    print(error)
late.name = "a"
print(late.name)
late.start()
print(late.count)
