"""What an abstract collection holds is the container it is given."""

from collections.abc import Collection, Iterable, Sequence

counts = {"a": 1}
names: Iterable[str] = counts.keys()
numbers: Sequence[int] = range(3)
counts["b"] = 2
print(list(names), names, numbers)


def late(names: Iterable[str], d: dict[str, int]) -> list[str]:
    d["late"] = 1
    return list(names)


def shown(xs: Sequence[int]) -> str:
    return f"{xs} {len(xs)} {xs[-1]} {xs[:2]} {2 in xs}"


def total(xs: Iterable[int]) -> int:
    result = 0
    for x in xs:
        result += x
    return result


class Printer:
    def show(self, xs: Sequence[int]) -> str:
        return f"<{xs}>"


def main() -> None:
    d = {"a": 1}
    keys: Iterable[str] = d.keys()
    held: Collection[int] = d.values()
    d["b"] = 2
    print(list(keys), keys, len(held), sum(held), 2 in held)
    print(late(d.keys(), d), late(d, {}))
    t: tuple[int, ...] = tuple([1, 2])
    print(shown(range(3)), shown((1, 2)), shown([1]), shown(t))
    print(total(range(4)), total(d.values()), total({1, 2}), total(t))
    p = Printer()
    print(p.show(t), p.show((1, 2)), p.show(range(2)), p.show([3]))
    numbered = {1: "a"}
    whole: Iterable[int] = numbered
    numbered[2] = "b"
    items: Iterable[int] = t
    print(list(whole), whole, items)


main()
