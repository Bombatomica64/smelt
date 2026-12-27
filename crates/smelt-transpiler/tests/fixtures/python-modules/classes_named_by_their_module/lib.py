class Item:
    def __init__(self, n: int) -> None:
        self.n = n

    def doubled(self) -> int:
        return self.n * 2


class Tall(Item):
    def doubled(self) -> int:
        return self.n * 20


class Low(Item):
    def doubled(self) -> int:
        return self.n // 2


def made(of: type[Item]) -> int:
    return of(3).doubled()


def built[T: Item](of: type[T], n: int) -> T:
    return of(n)
