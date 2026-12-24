"""The text of an optional is that of the value it holds: `str`, not `repr`."""


class Label:
    def __init__(self, text: str) -> None:
        self.text = text

    def __str__(self) -> str:
        return f"<{self.text}>"

    def __repr__(self) -> str:
        return f"Label({self.text!r})"


class Page:
    title: str | None

    def __init__(self, title: str | None) -> None:
        self.title = title

    def line(self) -> str:
        return f"{self.title}|{self.title!r}|" + str(self.title)


def texts(x: str | None, y: Label | None, z: str | int | None) -> None:
    print(f"{x} {x!r} {x!s}", str(x), repr(x), x)
    print(f"{y} {y!r}", str(y), repr(y), y)
    print(f"{z} {z!r}", str(z), repr(z), z)
    print(f"[{x!s:>5}] [{x!r:<6}]", "[{!s:^7}]".format(x))
    print([x], (x, 1), {"k": x}, f"{[x]}", str((x, 1)))
    print("{} {!r}".format(x, x), "%s %r" % (x, x), "%s" % x)
    print("{} {}".format(y, z), "%s %s" % (y, z), [y], [z], {"k": z}, {1: y})


texts("a", Label("b"), "c")
texts(None, None, None)
texts("it's", Label("d"), 3)
print(Page("home").line(), Page(None).line())
names: list[str | None] = ["n", None]
print(" ".join(f"{name}" for name in names), " ".join(str(name) for name in names))
found: dict[str, str] = {"k": "v"}
print(f"{found.get('k')} {found.get('x')}", str(found.get("k")))
