class Outer:
    class Plain:
        def __init__(self, n: int) -> None:
            self.n = n

    class Deep:
        pass


def plain(values: list[object]) -> list[int]:
    return [value.n for value in values if isinstance(value, Outer.Plain)]


def kinds(values: list[object]) -> list[str]:
    found: list[str] = []
    for value in values:
        if isinstance(value, (Outer.Deep, str)):
            found.append("deep or text")
        elif isinstance(value, Outer.Plain):
            found.append(f"plain {value.n}")
        elif isinstance(value, Outer):
            found.append("outer")
        else:
            found.append("other")
    return found


mixed: list[object] = [Outer.Plain(3), Outer(), "a", Outer.Deep(), 4, Outer.Plain(5)]
print(plain(mixed))
print(kinds(mixed))
