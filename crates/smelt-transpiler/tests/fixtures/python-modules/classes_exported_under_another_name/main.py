from shop import Purchase, more


def total(extra: list[Purchase]) -> int:
    orders = more()
    orders.extend(extra)
    return sum(order.total for order in orders)


by_name: dict[str, Purchase] = {"a": more()[0]}
print(total([Purchase(5)]), by_name["a"].total, isinstance(more()[1], Purchase))
