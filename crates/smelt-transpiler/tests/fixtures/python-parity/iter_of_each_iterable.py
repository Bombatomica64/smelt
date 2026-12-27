from collections.abc import Iterator


class Bag:
    def __init__(self, items: list[int]) -> None:
        self.items = items

    def __iter__(self) -> Iterator[int]:
        return iter(self.items)


def words(text: str) -> Iterator[str]:
    return iter(text.split())


def main() -> None:
    it = iter([1, 2, 3])
    print(next(it), next(it), next(it), next(it, -1))
    for x in Bag([4, 5]):
        print(x)
    bag = iter(Bag([6]))
    print(next(bag), next(bag, 0), list(words("a b")), sum(iter(Bag([1, 2]))))
    twice = iter(iter({"k": 1}))
    print(next(twice), list(iter("ab")), list(iter((1, 2))), max(iter({3, 5})))
    live = [1]
    walk = iter(live)
    print(next(walk))
    live.append(2)
    print(next(walk), list(walk))
    pairs = iter([1, 2, 3, 4])
    print(list(zip(pairs, pairs)))
    try:
        next(iter([0][1:]))
    except StopIteration:
        print("done")


main()
