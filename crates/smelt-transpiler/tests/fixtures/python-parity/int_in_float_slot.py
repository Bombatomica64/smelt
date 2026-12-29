import math


def every(x: float, xs: list[float]) -> None:
    print(
        isinstance(x, int),
        x + 0.5,
        0.5 + x,
        x - 0.5,
        x * 1.5,
        x / 2,
        x // 1.5,
        x % 1.5,
        x**0.5,
        -x * 1.0,
        abs(x) + 0.5,
    )
    print(
        x == 2,
        x != 2,
        x < 3,
        x <= 2.5,
        x > 1,
        1 < x < 3,
        x in xs,
        not x,
        bool(x),
        int(x),
        float(x),
    )
    print(
        math.sqrt(x),
        math.floor(x),
        math.ceil(x),
        math.isnan(x),
        math.sin(x),
        math.trunc(x),
    )
    print(
        round(x),
        round(x + 0.25, 1),
        max(x, 2.5),
        min(x, 0.5),
        sum([x, 0.5]),
        sum(xs),
        max(xs),
        sorted([x, 0.5])[0],
        f"{x:.2f}",
        f"{x:8.3f}|",
        f"{x:,.1f}",
        "%.2f" % x,
        divmod(x, 1.5),
        pow(x, 0.5),
    )
    total = 0.0
    total += x
    x += 0.5
    x *= 2.0
    print(total, x)
    y = x
    y = 1.5
    print(y, [v * x for v in xs], x if x else 0.5)


every(2, [1.5, 2.0])
every(2.5, [1.5, 2.0])


class Box:
    def __init__(self, width: float) -> None:
        self.width = width

    def area(self) -> float:
        return self.width * 2.5

    def told(self) -> str:
        return "int" if isinstance(self.width, int) else "float"


print(Box(2).area(), Box(2).told(), Box(2.5).told())
