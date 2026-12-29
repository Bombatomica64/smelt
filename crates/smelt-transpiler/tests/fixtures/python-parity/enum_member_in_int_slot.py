from enum import IntEnum


class Level(IntEnum):
    LOW = 1
    HIGH = 2


def every(n: int, xs: list[int], by: dict[int, str]) -> None:
    print(
        isinstance(n, Level),
        n,
        n + 1,
        1 + n,
        n - 1,
        n * 2,
        n / 2,
        n // 2,
        n % 2,
        n**2,
        -n,
        +n,
        ~n,
        abs(n),
        n & 1,
        n | 4,
        n ^ 1,
        n << 1,
        n >> 1,
    )
    print(
        n == 2,
        n != 2,
        n < 3,
        n <= 2,
        n > 1,
        n >= 2,
        1 < n < 3,
        n in xs,
        n in by,
        n in (1, 2),
        n in {1, 2},
        not n,
    )
    print(
        round(n),
        round(n, 1),
        pow(n, 2),
        pow(n, 2, 3),
        divmod(n, 2),
        hex(n),
        bin(n),
        oct(n),
        chr(n + 65),
        chr(n),
        int(n),
        float(n),
        str(n),
        bool(n),
    )
    print(
        max(n, 1),
        min(n, 5),
        sum([n, 1]),
        max([n, 1]),
        sum(range(n)),
        list(range(n)),
        list(range(0, 10, n)),
        "ab" * n,
        [0] * n,
        n * "x",
    )
    print(
        xs[n], xs[:n], xs[n:], by[n], by.get(n), by.get(n, "no"), "abc"[n], (5, 6, 7)[0]
    )
    print(
        f"{n}",
        f"{n:03d}",
        f"{n:>4}",
        "%d" % n,
        "%s" % n,
        "{}".format(n),
        n if n else 0,
        n or 5,
        n and 6,
    )
    total = 0
    total += n
    count = n
    count += 1
    n += 1
    print(total, count, n)
    while n > 0:
        n -= 1
    for i in range(n, n + 2):
        print(i)
    m = n
    m = 5
    print(
        m,
        [i + n for i in xs],
        {n: 1},
        {n, 7},
        (n, 1),
        [n],
        sorted([n, 3, 1]),
        sorted(xs, key=lambda v: v % (n + 2)),
    )
    match n:
        case 7:
            print("seven")
        case 0:
            print("zero")
        case _:
            print("other")


every(Level.HIGH, [1, 2, 3], {2: "b", 1: "a"})
every(2, [1, 2, 3], {2: "b", 1: "a"})


class Counter:
    total: int

    def __init__(self, total: int) -> None:
        self.total = total

    def add(self, n: int) -> int:
        self.total += n
        return self.total

    def asked(self) -> bool:
        return isinstance(self.total, Level)


c = Counter(Level.LOW)
print(c.asked(), c.add(Level.HIGH), c.asked(), c.total)


def picked(n: int, x: float) -> str:
    word = ""
    match n:
        case 1:
            word = "one"
        case 2:
            word = "two"
        case _:
            word = "many"
    match x:
        case 1:
            word += " unit"
        case 2.5:
            word += " half"
    return word + str(isinstance(n, Level)) + str(isinstance(x, int))


print(picked(Level.HIGH, 1), picked(1, 2.5), picked(3, 1.0))
