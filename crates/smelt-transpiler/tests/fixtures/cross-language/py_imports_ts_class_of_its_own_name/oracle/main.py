from lib import Order as Remote
from lib import describe


class Order:
    def __init__(self, ref: str) -> None:
        self.ref = ref

    def label(self) -> str:
        return "py " + self.ref


a = Remote("1")
b = Order("2")
print(describe(a), b.label())
