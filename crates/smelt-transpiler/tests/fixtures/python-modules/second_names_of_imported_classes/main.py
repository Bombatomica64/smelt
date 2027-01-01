import shop
from shop import Count, Failure, Purchase, Refused, Seat, Shade, newest
from shop import Order as Bought


def counted(orders: list[Purchase]) -> Count:
    return len(orders)


def main() -> None:
    orders: list[Purchase] = [Purchase(1), Bought(3), shop.Order(2)]
    print(counted(orders), newest(orders).number, isinstance(orders[0], Purchase))
    try:
        raise Failure("late")
    except Failure as error:
        print(type(error).__name__, error)
    seat: Seat = Seat(2, 5)
    row, _ = seat
    print(seat, row, seat.seat, hash(seat) == hash((2, 5)), {seat: Shade.RED}[Seat(2, 5)])
    try:
        raise Refused("no")
    except Refused as refused:
        print(type(refused).__name__, refused)


main()
