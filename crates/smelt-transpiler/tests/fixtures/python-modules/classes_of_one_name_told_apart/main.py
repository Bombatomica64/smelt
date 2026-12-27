import shop
import stock
from shop import Order


def kind(thing: object) -> str:
    if isinstance(thing, stock.Order):
        return "stock order"
    if isinstance(thing, Order):
        return "shop order"
    return "other"


def main() -> None:
    a = Order("a")
    b = stock.Order("b")
    print(type(a) is type(b), type(a) == Order, type(b).__name__)
    print(isinstance(a, stock.Order), stock.same(a), stock.same(b), kind(a), kind(b))
    for refuse in (shop.refuse, stock.refuse):
        try:
            refuse("no")
        except shop.RefusedError as error:
            print("shop", repr(error))
        except stock.RefusedError as error:
            print("stock", repr(error))


main()
