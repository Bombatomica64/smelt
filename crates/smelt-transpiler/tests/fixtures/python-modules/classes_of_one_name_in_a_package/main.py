from collections.abc import Callable

import pkg
import pkg.a as first
from c import hidden, star
from doubled import Times as Product
from doubled import inc
from pkg import Order, Pair, b, make


class Times:
    def __init__(self, word: str) -> None:
        self.word = word

    def __call__(self, f: Callable[[int], int]) -> Callable[[int], str]:
        def inner(x: int) -> str:
            return self.word * f(x)

        return inner


@Times("ab")
def two_words(x: int) -> int:
    return x


@Product(5)
def five(x: int) -> int:
    return x


def shadow(Order: int) -> int:
    return Order + 1


def names(orders: list[Order]) -> dict[str, Order]:
    return {order.ref: order for order in orders}


one = make("one")
two = b.wrap(one)
print(one, two, two.total(), shadow(3))
print(Order.empty(), Order.join(one, make("x")).ref, one.note().text)
print(Pair(1, 2), b.Pair("l", "r"), first.Mode.FAST.next(), b.Mode.SLOW)
print(pkg.Order("q") == Order("q"))
print(
    sorted(names([one, make("two")])),
    first.boxed("in").get(),
    b.hidden(),
    hidden(),
    star(),
)
print(first.LIMIT, isinstance(two, Order), isinstance(two, pkg.Later))
print(inc(1), two_words(2), five(1))
