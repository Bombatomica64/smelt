from collections.abc import Iterable, Sequence


def three() -> Iterable[int]:
    return {3}


def one_type() -> None:
    x = three()
    print(x, sum(x))


def listed(b: bool) -> Iterable[int]:
    return {3} if b else [3]


def counted(b: bool) -> Iterable[int]:
    if b:
        return (1, 2)
    return range(3)


def several_types() -> None:
    print(
        listed(True), listed(False), counted(True), counted(False), sum(counted(False))
    )


d = {"a": 1}
xs: Iterable[str] = ["z"]
print(xs)
xs = d.keys()
d["b"] = 2
print(xs)


class Holder:
    def __init__(self, items: Iterable[int]) -> None:
        self.items = items
        self.copy = self.items


def make() -> Iterable[int]:
    return {3}


def give():
    return make()


def read_without_annotation() -> None:
    xs = make()
    ys = xs
    print(xs, sum(ys), give(), [make(), xs])
    h = Holder((1, 2))
    k = Holder({5: 1})
    held = h.items
    print(held, k.copy, [h.items, k.items])
    both = h.items if len(give()) == 2 else k.items
    print(both)


class Printer:
    def show(self, xs: Iterable[int]) -> None:
        print(xs, list(xs))


def parameters_of_a_method() -> None:
    p = Printer()
    p.show([1])
    p.show({2})
    p.show((3,))
    p.show({4: 1}.keys())


class Rows:
    def __init__(self, rows: Sequence[int]) -> None:
        self.rows: Sequence[int] = rows


def walk(xs: list[int] | tuple[int, ...] | frozenset[int]) -> None:
    seen: list[int] = []
    for x in xs:
        if isinstance(xs, list) and len(xs) < 5:
            xs.append(x + 10)
        seen.append(x)
    print(seen)


def loops() -> None:
    walk([1, 2])
    walk((1, 2))
    walk(frozenset({3}))
    for held in (Rows([1]), Rows((2, 3))):
        for row in held.rows:
            print(row, end=" ")
    mixed: list[int] | str = "ab"
    for part in mixed:
        print(part)


one_type()
several_types()
read_without_annotation()
parameters_of_a_method()
loops()
