import kinds as k
from kinds import Named, Num, Op, Pair, Pred
from kinds import Pair as Two
import lib_exc
from lib_exc import Boom, check, where
from lib_exc import Soft as S
from b import Node, build


def swap(p: Pair[int]) -> Two[int]:
    return (p[1], p[0])


def keep(xs: list[int], p: Pred[int]) -> list[int]:
    return [x for x in xs if p(x)]


def half(n: Num) -> float:
    return n / 2


def run(op: Op) -> int:
    return op(3) + op(a=1, b=5)


def mul(a: int, b: int = 2) -> int:
    return a * b


def total(d: Named[int]) -> int:
    return sum(d.values())


def far(p: k.Pair[str]) -> str:
    return p[0] + p[1]


print(swap((1, 2)), keep([1, 2, 3], lambda n: n > 1), half(3))
print(run(mul), total({"a": 1, "b": 4}), far(("x", "y")))


class Mine(Boom):
    def __init__(self) -> None:
        super().__init__(9)


x, y = where()
print(x + y, {where()}, where() == (3, 4), check(1))
for n in range(3):
    try:
        if n == 0:
            check(-1)
        elif n == 1:
            raise Mine
        else:
            raise S(5)
    except S as s:
        print("soft", s.code, s)
    except Boom as e:
        print("boom", e.code, e)


t = build(("x", "y"))
print(t.names, t.add_all([Node("z")]), build({"q"}).names)
