from __future__ import annotations


class Step:
    def __init__(self, name: str) -> None:
        self.name = name

    def after(self) -> Step | Stop | None:
        return Step("b") if self.name == "a" else Stop() if self.name == "b" else None

    def pair(self, early: bool) -> Step | Stop:
        return Step("p") if early else Stop()

    def text(self, early: bool) -> Stop | str:
        return Stop() if early else "text"


class Stop:
    def __init__(self) -> None:
        self.name = "stop"

    def after(self) -> Step | Stop | None:
        return None


def one(x: Step | Stop | None) -> str:
    if x is None:
        return "none"
    return x.name


for start in (Step("a"), Step("b"), Step("c")):
    print(one(start.after()))
s = Step("s")
print(s.pair(True).name, s.pair(False).name, one(Stop().after()))


def show(held: Stop | str) -> None:
    if isinstance(held, str):
        print(held)
    else:
        print(held.name)


show(s.text(True))
show(s.text(False))
