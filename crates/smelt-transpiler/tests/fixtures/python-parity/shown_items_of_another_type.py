"""Items that are only shown, read off containers that hold another type."""

from typing import Any


def spill(target: Any, value: Any) -> None:
    target.append(value)


def main() -> None:
    xs = [1, 2]
    spill(xs, "s")
    for x in xs:
        print(x)
    for x in xs:
        print(f"<{x}>", str(x), repr(x), x == 2)
    print(xs[2], xs[-1], [str(x) for x in xs])
    print(xs.pop(), xs.pop(0), xs)
    spill(xs, "t")
    xs.pop()
    for i, x in enumerate(xs):
        print(i, x)
    counts = {"a": 1}
    slot: Any = counts
    slot["b"] = "x"
    print(counts["b"], counts.get("b"))
    for key in counts:
        print(key)
    for key, value in counts.items():
        print(key, value)
    for value in counts.values():
        print(value)
    print(counts.pop("b"), counts)
    slot["b"] = None
    del counts["b"]
    first: Any = xs[0]
    y = xs[0]
    print(first, y, isinstance(y, int))


main()
