class Money:
    def __init__(self, amount: int, currency: str) -> None:
        self.amount = amount
        self.currency = currency

    def __eq__(self, other: object) -> bool:
        if not isinstance(other, Money):
            return False
        if self.currency != other.currency:
            raise ValueError("mixed")
        return self.amount == other.amount


def has(items: list[Money], item: Money) -> bool:
    return item in items


def place(items: list[Money], item: Money) -> int:
    return items.index(item)


def same(a: tuple[Money, int], b: tuple[Money, int]) -> bool:
    return a == b


a, b, c = Money(1, "EUR"), Money(1, "EUR"), Money(1, "USD")
for item in [a, b, c]:
    try:
        print(has([a], item), place([a], item), same((a, 1), (item, 1)))
    except ValueError as error:
        print("caught", error)
try:
    [a, b].remove(c)
except ValueError as error:
    print("remove", error)
nested = {"k": [a]}
try:
    print(nested == {"k": [b]}, nested == {"k": [c]})
except ValueError as error:
    print("nested", error)
x: object = a
y: object = b
print(x == y, x == 3, [x] == [y], x in [y])
print((a, 2) == (b, 2), a in (b, c), [a, b].count(a))
