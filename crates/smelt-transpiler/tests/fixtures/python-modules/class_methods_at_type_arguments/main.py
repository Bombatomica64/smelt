from lib import Seq


class Item:
    def __init__(self, n: int) -> None:
        self.n = n


class Items(Seq[Item]):
    pass


class Words(Seq[str]):
    def joined(self) -> str:
        return ",".join(self.items)


print(Items.of(Item(4)).items[0].n + 1, Items([Item(2)]).of(Item(3)).items[0].n)
print(Words.pair("a", "b"), Seq([1]).of(2).items, Words(["c"]).joined())
