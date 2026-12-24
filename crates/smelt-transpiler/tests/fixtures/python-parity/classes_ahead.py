from __future__ import annotations


class Step:
    def __init__(self, name: str) -> None:
        self.name = name

    @property
    def next(self) -> Step | Stop | None:
        return Step("b") if self.name == "a" else Stop() if self.name == "b" else None

    def pair(self, early: bool) -> Step | Stop:
        return Step("p") if early else Stop()

    def text(self, early: bool) -> Stop | str:
        return Stop() if early else "text"


class Stop:
    def __init__(self) -> None:
        self.name = "stop"
        self.next: Step | Stop | None = None


def walked(start: Step | Stop | None) -> str:
    names: list[str] = []
    at = start
    while at is not None:
        names.append(at.name)
        at = at.next
    return "-".join(names)


def two(x: Step | Stop) -> str:
    y = x.next
    if y is None:
        return "none"
    z = y.next
    return y.name if z is None else y.name + z.name


print(walked(Step("a")), walked(Step("c")), walked(Stop()), two(Step("a")), two(Step("b")), two(Stop()))
s = Step("s")
print(s.pair(True).name, s.pair(False).name)
for early in (True, False):
    held = s.text(early)
    print(held if isinstance(held, str) else held.name)
