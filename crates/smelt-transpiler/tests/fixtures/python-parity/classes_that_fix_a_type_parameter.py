"""Class methods and overrides of a generic class, in a class that fixes its type parameter."""


class Seq[T]:
    def __init__(self, items: list[T]) -> None:
        self.items = items

    @classmethod
    def of(cls, x: T) -> "Seq[T]":
        return cls([x])

    @staticmethod
    def pair(x: T, y: T) -> list[T]:
        return [x, y]

    def me(self, extra: "Seq[T]") -> "Seq[T]":
        return self


class Nums(Seq[int]):
    def me(self, extra: Seq[int]) -> Seq[int]:
        print("nums")
        extra.items.append(9)
        return extra


def go[T](s: Seq[T], extra: Seq[T]) -> Seq[T]:
    return s.me(extra)


n = Nums([1])
e = Seq([2])
got = go(n, e)
got.items.append(5)
print(got.items, e.items, got is e, go(Seq(["a"]), Seq(["b"])).items)
s: Seq[int] = n
print(s.me(e).items)
print(s.of(3).items[0] + 1, Seq.of("a").items[0].upper(), Seq.pair(1.5, 2)[0])
print(Nums.of(5).items[0] + 1, Nums([1]).of(7).items, Nums.pair(1, 2))
