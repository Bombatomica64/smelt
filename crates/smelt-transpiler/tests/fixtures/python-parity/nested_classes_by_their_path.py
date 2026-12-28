from dataclasses import dataclass


class Outer:
    @dataclass
    class Inner:
        n: int

    class Plain:
        def __init__(self) -> None:
            self.n = 1


class Other:
    @dataclass
    class Inner:
        s: str

    @dataclass
    class Only:
        s: str


def make() -> Outer.Inner:
    return Outer.Inner(4)


def same() -> Other.Inner:
    return Other.Inner("k")


one = Outer.Inner(1)
two = Other.Inner("x")
three = make()
four = same()
five = [Outer.Inner(3), Outer.Inner(5)]
six = {"a": Other.Only("q")}
seven = Outer.Plain()
eight = [item for item in five]
print(one, two, three, four, five, six, seven.n, eight)
reveal = (one, two)
print(reveal[0].n, reveal[1].s)
one = Outer.Inner(2)
print(one)


def local() -> None:
    a = Outer.Inner(1)
    b = Other.Inner("x")
    c = [a, a]
    d = (a, b)
    print(a, b, c, d, make().n)


local()
