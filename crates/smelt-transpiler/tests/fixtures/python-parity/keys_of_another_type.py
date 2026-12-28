from typing import Any


class P:
    def __init__(self, n: int) -> None:
        self.n = n

    def __eq__(self, other: object) -> bool:
        return isinstance(other, P) and other.n == self.n

    def __hash__(self) -> int:
        return hash(self.n)

    def __repr__(self) -> str:
        return f"P{self.n}"


def floats(d: dict[float, str], flag: bool, n: int) -> None:
    print(flag in d, n in d, n not in d, 7 in d, 2**53 + 1 in d, "a" in d)
    print(d.get(flag), d.get(n), d.get(7), d.get(flag, "none"), d.get(7, "none"))
    print(d[flag], d.setdefault(flag, "z"))
    print(d.pop(n), d.pop(7, "gone"), d)
    del d[2]
    print(d)
    try:
        del d[flag]
    except KeyError as error:
        print("no", error)
    try:
        d.pop(n)
    except KeyError as error:
        print("no", error)
    d[flag] = "back"
    print(len(d), d.get(True))


def ints(d: dict[int, list[int]], flag: bool, half: float) -> None:
    print(
        flag in d,
        half in d,
        1.0 in d,
        d.get(flag),
        d.get(1.0),
        d.get(half),
        d.get(1.0, []),
    )
    found = d.get(1.0)
    if found is not None:
        found.append(9)
    print(d)


def anything(d: dict[str, int], k: Any) -> None:
    try:
        print(k in d, d.get(k), d.get(k, 5))
        print(d.pop(k, 7), d)
        del d[k]
    except KeyError as error:
        print("KeyError", error)
    except TypeError as error:
        print("TypeError", error)


def pairs(d: dict[tuple[str, Any], int], s: set[tuple[str, Any]]) -> None:
    print(
        d.get(("a", 1)),
        ("a", 1) in d,
        ("a", 2) in d,
        ("q", P(1)) in d,
        d.get(("q", P(1)), 0),
    )
    d.setdefault(("a", 1), 50)
    d.setdefault(("b", 1), 60)
    del d["a", 1]
    print(d.pop(("q", P(1))), d)
    print(("a", 1) in s, ("a", 5) in s)
    s.discard(("a", 1))
    print(s)


def members(s: set[float], t: set[int], flag: bool) -> None:
    print(flag in s, 1 in s, 1.0 in t, 1.5 in t, flag in t, "x" in t)
    s.discard(flag)
    t.discard(1)
    print(s, t)
    try:
        s.remove(1)
    except KeyError as error:
        print("no", error)


def absent(d: dict[str, int], k: str | None) -> None:
    print(k in d, None in d)


floats({1.0: "a", 2.0: "b", 0.5: "c", 9007199254740992.0: "big"}, True, 1)
ints({1: [1], 2: []}, True, 2.5)
for key in ("a", "zz", 3, None, 1.5, [1], ("a",)):
    anything({"a": 1, "b": 2}, key)
pairs({("a", 1): 1, ("a", "x"): 2, ("q", P(1)): 3}, {("a", 1), ("b", 2)})
members({1.0, 2.5}, {1, 2}, True)
absent({"a": 1}, "a")
absent({"a": 1}, None)
either: dict[int | str, int | str] = {}
either[1] = "x"
print(
    either.setdefault(1, 5),
    either.setdefault(2, 5),
    either.setdefault("a", "b"),
    either,
)
absent: dict[str | None, int | None] = {None: 1}
print(absent.setdefault("c", 5), absent.setdefault(None, 7), absent)
