class Meter:
    def __init__(self) -> None:
        self.seen = 0
        self.marks: list[int] = []

    @property
    def next(self) -> int:
        self.seen += 1
        self.marks.append(self.seen)
        return self.seen


class Fancy(Meter):
    pass


def three(a: int, b: int, c: int) -> str:
    return f"{a}|{b}|{c}"


def fields(m: Meter) -> str:
    return three(m.seen, m.next, m.seen) + " " + three(m.next, m.seen, m.next)


def texts(m: Fancy) -> str:
    marks = m.marks
    return f"{m.seen} {m.next} {m.seen} {len(marks)} {[m.next, m.seen]} {(m.seen, m.next, m.seen)}"


def beside(m: Meter, n: int) -> str:
    return three(m.next, n + 1, n)


print(beside(Meter(), 4))
print(fields(Meter()))
print(texts(Fancy()))
g = Meter()
print(g.next, g.seen, g.next, g.seen, g.next + g.seen * g.next, {g.next: g.seen})
xs = [0, 0, 0, 0, 0, 0, 0, 0, 0, 0]
xs[g.seen] = g.next
xs[g.next] = g.seen
print(xs, g.seen, g.next < g.seen)
