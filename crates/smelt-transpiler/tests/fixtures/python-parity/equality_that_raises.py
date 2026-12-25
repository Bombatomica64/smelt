class Money:
    def __init__(self, amount: int, currency: str) -> None:
        self.amount = amount
        self.currency = currency

    def __eq__(self, other: object) -> bool:
        if not isinstance(other, Money):
            return False
        if self.currency != other.currency:
            raise ValueError(f"cannot compare {self.currency} and {other.currency}")
        return self.amount == other.amount


a, b, c = Money(1, "EUR"), Money(1, "EUR"), Money(1, "USD")
print(a == b, a != b)
try:
    print(a == c)
except ValueError as error:
    print("direct", error)
try:
    print(c in [a, b])
except ValueError as error:
    print("in", error)
try:
    print([a] == [c])
except ValueError as error:
    print("list", error)
