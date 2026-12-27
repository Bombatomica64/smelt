from dataclasses import dataclass, field


@dataclass(frozen=True)
class P:
    a: int
    b: int = field(hash=False)
    c: int = field(hash=True, compare=False)
    d: int = field(compare=False)


def look(d: dict[object, str], key: object) -> str:
    return d.get(key, "missing")


p = P(1, 2, 3, 4)
print(hash(p) == hash((1, 3)), hash(p) == hash(P(1, 9, 3, 9)), hash(p) == hash(P(1, 2, 8, 4)))
print(hash(p))
o: object = p
print(hash(o) == hash(p))
print(p == P(1, 2, 8, 9), p == P(1, 3, 3, 4))
print({p: "x"}.get(P(1, 2, 3, 9), "missing"), {p: "x"}.get(P(1, 9, 3, 4), "missing"), {p: "x"}.get(P(1, 2, 8, 4), "missing"))
d: dict[object, str] = {p: "y"}
print(look(d, P(1, 2, 3, 9)), look(d, P(1, 9, 3, 4)), look(d, P(1, 2, 8, 4)), look(d, 3))
