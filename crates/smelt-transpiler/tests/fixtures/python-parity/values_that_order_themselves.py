"""Sorting instances of classes with an order of their own, and keys that are such instances."""

class Card:
    def __init__(self, rank: int, suit: str) -> None:
        self.rank = rank
        self.suit = suit

    def __lt__(self, other: "Card") -> bool:
        if self.rank < 0 or other.rank < 0:
            raise ValueError(f"bad card {self.suit}{other.suit}")
        return self.rank < other.rank

    def __repr__(self) -> str:
        return f"{self.suit}{self.rank}"


cards = [Card(3, "a"), Card(1, "b"), Card(3, "c"), Card(2, "d")]
print(sorted(cards), sorted(cards, reverse=True))
print(min(cards), max(cards), min(cards, key=lambda c: c.suit))
print(max(cards[0], cards[2]), min(cards[1], cards[3]))
same = cards
cards.sort()
print(same)
cards.sort(reverse=True)
print(same)
words = ["bb", "a", "ccc"]
print(sorted(words, key=lambda w: Card(len(w), w)), max(words, key=lambda w: Card(len(w), w)))
words.sort(key=lambda w: Card(-len(w) + 5, w))
print(words, min("b", "a"), max("b", "a", "c"))
try:
    sorted([Card(1, "x"), Card(-1, "y")])
except ValueError as error:
    print(error)
try:
    max([Card(1, "x"), Card(-1, "y")])
except ValueError as error:
    print(error)
held = [Card(5, "p"), Card(1, "q")]
bad = [*held, Card(-2, "r")]
try:
    bad.sort()
except ValueError as error:
    print(error, len(bad), sum(c.rank for c in bad))
print(max(held, default=None), min([c for c in held if c.rank > 9], default="none"))
print(sorted([(2, Card(1, "z")), (1, Card(4, "y")), (1, Card(3, "x"))]))
print(sorted([[3, 1], [1, 2], [1]]), min([[2], [1, 5]]))
