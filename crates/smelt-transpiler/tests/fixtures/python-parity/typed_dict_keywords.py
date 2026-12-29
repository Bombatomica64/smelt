from typing import NotRequired, TypedDict, Unpack


class Opts(TypedDict):
    a: int
    b: NotRequired[str]


def f(**kw: Unpack[Opts]) -> None:
    print(kw, kw["a"], kw.get("b"))
    kw["a"] += 1
    print(kw)


def g(name: str, *rest: int, **kw: Unpack[Opts]) -> int:
    if "b" in kw:
        print(name, kw["b"])
    f(**kw)
    return kw["a"] + len(rest)


class Box:
    def __init__(self, **kw: Unpack[Opts]) -> None:
        self.opts: Opts = kw

    def show(self, times: int = 1, **kw: Unpack[Opts]) -> str:
        return f"{times} {kw} {self.opts}"


def outer() -> None:
    def nested(**kw: Unpack[Opts]) -> str:
        return str(kw)

    print(nested(b="n", a=5))


f(a=1)
f(b="x", a=2)
given: Opts = {"b": "y", "a": 3}
f(**given)
print(given)
print(g("n", 1, 2, a=4, b="z"), g("m", a=1))
print(Box(a=1).show(b="q", a=2), Box(**given).show(3, **given), Box(**given).show(times=4, **given))
outer()
