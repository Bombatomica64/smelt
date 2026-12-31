"""Containers of literal texts, which are a Rust enum: views, loops and slots."""

from collections import Counter, OrderedDict, defaultdict, deque
from collections.abc import Iterable, KeysView, Sequence
from typing import Any, Literal

Side = Literal["left", "right"]


def shown(xs: Iterable[Side]) -> list[str]:
    return [x.upper() for x in xs]


def first(xs: Sequence[Side]) -> Side:
    return xs[0]


def keys_of(d: dict[Side, int]) -> KeysView[Side]:
    return d.keys()


def untyped(x: Any) -> str:
    return f"{x} {len(x)}"


def main() -> None:
    d: dict[Side, int] = {"left": 1}
    ks = keys_of(d)
    held: Iterable[Side] = d.keys()
    pairs = d.items()
    d["right"] = 2
    print(ks, list(held), pairs, "left" in ks, ks == {"left", "right"})
    print(shown(d.keys()), shown(d), shown(("left",)), first(["right", "left"]))
    o: OrderedDict[Side, int] = OrderedDict()
    o["left"] = 1
    o["right"] = 2
    try:
        for k in o:
            print(k)
            o.move_to_end(k)
    except RuntimeError as e:
        print(e)
    n: defaultdict[Side, int] = defaultdict(int)
    for side in o:
        n[side] += o[side]
    print(dict(n), o.keys(), untyped(d.keys()), untyped(o.items()))
    q: deque[Side] = deque(["left", "right"])
    for s in q:
        print(s, end=" ")
    c: Counter[Side] = Counter(q)
    for s, count in c.items():
        print(s, count, end=";")
    print()
    items: dict[int, Side] = {1: "left"}
    vs = items.values()
    items[2] = "right"
    print(vs, list(vs), [*vs, "left"], (*vs, "right"))
    modes: list[tuple[Side, range]] = [("left", range(3)), ("right", range(1))]
    for name, r in modes:
        print(name, r, len(r))


main()
