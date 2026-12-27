class Order:
    def __init__(self, ref: str) -> None:
        self.ref = ref

    def label(self) -> str:
        return "ts " + self.ref


def describe(o: Order) -> str:
    return o.label()
