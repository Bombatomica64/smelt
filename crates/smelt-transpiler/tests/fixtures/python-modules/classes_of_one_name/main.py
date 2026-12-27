import shop
import stock
from shop import Line, Order, RefusedError, Status
from stock import Order as StockOrder


class Brick:
    def price(self) -> int:
        return 3

    def weight(self) -> int:
        return 7


def kind(thing: object) -> str:
    match thing:
        case StockOrder():
            return "stock order"
        case Order():
            return "shop order"
        case stock.Line():
            return "stock line"
        case Line():
            return "shop line"
        case _:
            return "other"


def main() -> None:
    a = Order("a1")
    b = StockOrder("b1", 4)
    print(a.label(), "|", b.label())
    print(
        type(a).__name__,
        type(b).__name__,
        isinstance(b, Order),
        isinstance(b, stock.Order),
    )
    print(Line("s", a).sku, stock.Line(1, [2, 3]))
    print(
        stock.Line(1, [2]) == stock.Line(1, [2]),
        kind(stock.Line(1, [])),
        kind(Line("s", a)),
        kind(a),
        kind(b),
        kind(3),
    )
    print(
        Status.OPEN,
        stock.Status.FULL,
        repr(Status.PAID),
        repr(stock.Status.EMPTY),
        Status("open").name,
    )
    named = shop.row("x")
    binned = stock.row(2)
    print(
        shop.cost(Brick()),
        stock.burden(Brick()),
        named == shop.row("x"),
        binned == stock.row(3),
    )
    print(shop.hit(), shop.hit(), stock.miss(), stock.miss())
    for refuse in (shop.refuse, stock.refuse):
        try:
            refuse("no")
        except RefusedError as error:
            print("shop", type(error).__name__, error)
        except stock.RefusedError as error:
            print("stock", type(error).__name__, error)
    print(shop.make("z").ref)


main()
