def f(flag: bool) -> dict[str, int] | None:
    names: dict[str, int] | None = None
    wide: dict[float, str] | None = None
    seen: set[int] | None = None
    empty: set[str] | None = None
    row: tuple[int, str] | None = None
    items: list[int | None] | None = None
    if flag:
        names = {"a": 1}
        wide = {1.5: "x"}
        seen = {3}
        empty = set()
        row = (1, "b")
        items = [1, None]
    print(names, wide, seen, empty, row, items)
    names = {}
    names["k"] = 2
    return names


class Holder:
    def __init__(self) -> None:
        self.names: dict[str, int] | None = None
        self.seen: set[int] | None = None

    def fill(self) -> None:
        self.names = {"z": 1}
        self.seen = {4}
        self.seen.add(5)
        self.names["y"] = 2


holder = Holder()
holder.fill()
print(holder.names, holder.seen)
print(f(True), f(False))
