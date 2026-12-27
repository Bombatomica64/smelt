class Order:
    def __init__(self, total: int) -> None:
        self.total = total


def more() -> list[Order]:
    return [Order(1), Order(2)]
