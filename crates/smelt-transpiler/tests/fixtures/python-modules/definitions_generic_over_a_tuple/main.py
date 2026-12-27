import kinds
from kinds import Row, Tagged, Task, Us, mk, tagged


def label() -> str:
    return "main"


def show(a: int, b: str) -> None:
    print(label(), a, b)


def swap(t: Tagged[int]) -> tuple[int, str]:
    return (t[1], t[0])


def last(*a: *Us) -> tuple[*Us]:
    return a


print(tagged(1, 2.5), swap(tagged(3)), last("z"))
r = mk(1, "a")
print(r.cells, r.pre(None), kinds.mk(2).cells)
q: Row[int, str] = Row(4, "q")
print(q.pre(True))
Task(show, (1, "x")).run()
