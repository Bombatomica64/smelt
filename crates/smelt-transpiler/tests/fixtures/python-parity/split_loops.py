# Loops marked `@parallel` over Python's whole numbers, which have no limit: numbers past 64 bits, lists that are
# too short or the same, a range that does not begin at 0, and what Python throws in the middle.
def total(xs: list[int], start: int) -> int:
    s = start
    # @parallel
    for x in xs:
        s += x
    return s


def some(xs: list[int], over: int) -> int:
    s = 7
    # @parallel
    for x in xs:
        if x > over:
            s -= x * over
    return s


def double(xs: list[int], out: list[int]) -> None:
    # @parallel
    for i in range(len(xs)):
        out[i] = xs[i] * 2 + i


def squares(xs: list[int], out: list[int], start: int, stop: int) -> int:
    c = 0
    # @parallel
    for i in range(start, stop):
        out[i] = xs[i] * xs[i]
        if xs[i] > 50:
            c += i
    return c


def small(xs: list[int], flags: list[bool], halves: list[float]) -> None:
    # @parallel
    for i in range(len(xs)):
        flags[i] = xs[i] > 50
        halves[i] = 0.5 if xs[i] > 7 else 0.25


def steps(out: list[int], by: int) -> None:
    # @parallel
    for i in range(0, len(out), by):
        out[i] = i


def floats(ws: list[float], out: list[float]) -> None:
    # @parallel
    for i in range(len(ws)):
        out[i] = ws[i] * 0.1


def extremes(xs: list[int], start: int) -> list[int]:
    high, low, top = start, start, start
    seen = False
    n = 0
    # @parallel
    for x in xs:
        if x > high:
            high = x
        if x <= low:
            low = x
        top = max(x, top)
        if x == 7:
            seen = True
        n += x
    return [high, low, top, int(seen), n]


def attempt(xs: list[int], out: list[int], start: int, stop: int) -> str:
    try:
        return str(squares(xs, out, start, stop))
    except IndexError as error:
        return f"IndexError: {error}"


n = 120000
xs = [(i * 7919) % 101 for i in range(n)]
wide = [x * 10**30 - 5 * 10**31 for x in xs]
out = [0] * n
print("total", total(xs, 0), total(wide, -3), total([], 4), total([2**63 - 1] * 5000, 1))
print("some", some(xs, 50), some(wide, 10**31), some(wide, 2**62))
double(xs, out)
print("double", total(out, 0), out[n - 1])
double(wide, out)
print("double wide", total(out, 0), out[5])
print("squares", squares(xs, out, 0, n), total(out, 0))
print("part", squares(wide, out, 1000, n - 1000), total(out, 0))
print("below", attempt(xs, out, -5, n), total(out, 0))
print("past", attempt(xs, out, 0, n + 1), total(out, 0))
short = [0] * 70000
print("short", attempt(xs, short, 0, n), total(short, 0))
print("far", attempt(xs, out, 2**70, 2**70 + 3), attempt(xs, out, 0, 2**70))
own = list(xs)
print("own", squares(own, own, 0, n), total(own, 0))
steps(out, 1)
print("steps", total(out, 0))
steps(xs, 3)
print("steps 3", total(xs, 0))
ws = [x / 7 for x in out]
halves = [0.0] * n
flags = [False] * n
small(xs, flags, halves)
print("small", sum(halves), sum(1 for flag in flags if flag))
floats(ws, halves)
print("floats", halves[n - 1], sum(halves))
print("extremes", extremes(xs, 5), extremes(wide, 0), extremes(wide, 10**40), extremes([], 2**70))
