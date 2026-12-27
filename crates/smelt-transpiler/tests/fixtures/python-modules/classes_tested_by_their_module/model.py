class Order:
    def __init__(self, total: int) -> None:
        self.total = total


class Refund(Order):
    pass
