import shop
import shop as store
from shop import Outer as O

print(O.Inner.of(1).n, O.Inner.twice(4), O.Inner.count, O.Color.RED, O.Color("r").name)
print(
    shop.Outer.Inner.of(1).n,
    shop.Outer.Inner.twice(4),
    shop.Outer.Inner.count,
    shop.Outer.Color.RED,
)
print(store.Outer.Inner(8).n)


class Mine(O.Inner):
    pass


made: O.Inner = Mine(7)
print(
    made.n,
    isinstance(made, O.Inner),
    isinstance(made, shop.Outer.Inner),
    type(made).__name__,
)
try:
    shop.fail()
except O.Broken as error:
    print("caught", error)
try:
    raise shop.Outer.Broken("x")
except shop.Outer.Broken as error:
    print("caught", error)
