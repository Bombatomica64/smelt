class Order:
    def __init__(self, ref: str) -> None:
        self.ref = ref

    def label(self) -> str:
        return "py " + self.ref


def make(ref: str) -> Order:
    return Order(ref)
