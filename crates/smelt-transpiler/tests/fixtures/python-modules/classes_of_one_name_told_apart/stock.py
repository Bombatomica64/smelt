import shop


class Order(shop.Order):
    pass


class RefusedError(Exception):
    pass


def refuse(why: str) -> None:
    raise RefusedError(why)


def same(order: shop.Order) -> bool:
    return isinstance(order, Order)
