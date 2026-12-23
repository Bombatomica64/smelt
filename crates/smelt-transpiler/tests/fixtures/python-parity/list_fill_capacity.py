# Lists a loop fills, whose number of turns is known, wrong, odd or huge.


def squares(n: int) -> list[int]:
    out: list[int] = []
    for i in range(n):
        out.append(i * i)
    return out


def headed(first: int, xs: list[int]) -> list[int]:
    out = [first]
    for x in xs:
        out.append(out[-1] + x)
    return out


def doubled(xs: list[int]) -> list[int]:
    return [x * 2 for x in xs]


def big(xs: list[int]) -> list[int]:
    return [x for x in xs if x > 2]


def stepped(n: int) -> list[int]:
    return [i for i in range(10, n, -3)]


def source(xs: list[int], seen: list[str]) -> list[int]:
    seen.append("source")
    return xs


def noted(xs: list[int], seen: list[str]) -> list[int]:
    out: list[int] = []
    for x in source(xs, seen):
        out.append(x)
    return out


def counted(limit: float) -> list[float]:
    out: list[float] = []
    i = 0.0
    while i < limit:
        if i == 3.0:
            raise ValueError("turn 3")
        out.append(i)
        i += 1.0
    return out


print(squares(4), squares(0), squares(-3))
print(headed(1, [2, 3]), headed(1, []))
print(doubled([1, 2, 3]), doubled([]), big([1, 2, 3, 4]))
print(stepped(0), stepped(20))

log: list[str] = []
print(noted([5, 6], log), log)

print(counted(2.5), counted(-1.0), counted(float("nan")))
for limit in [1e12, float("inf"), 1e308]:
    try:
        print(len(counted(limit)))
    except ValueError as error:
        print(error)
