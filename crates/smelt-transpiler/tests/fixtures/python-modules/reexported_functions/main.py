from other import both
from pkg import Couple, first, logged
import pkg.base


@logged
def go(p: Couple[int]) -> int:
    return p[0]


print(
    first([1, 2], (3, 4)), first([1], {5}), go((9, 8)), both({4}), pkg.base.total((5,))
)
