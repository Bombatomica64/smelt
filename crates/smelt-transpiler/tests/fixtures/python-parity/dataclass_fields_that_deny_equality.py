from dataclasses import dataclass


class Never:
    def __eq__(self, other: object) -> bool:
        return False


@dataclass
class Typed:
    n: Never


@dataclass
class Wide:
    n: object
    x: float


n = Never()
print(Typed(n) == Typed(n), Wide(n, 1.0) == Wide(n, 1.0), Wide(1, 1.0) == Wide(1, 1.0))
t = Typed(n)
w = Wide(n, 1.0)
print(t == t, w == w, [t] == [t], t in [t], [Typed(n)] == [Typed(n)])
nan = float("nan")
print(Wide(1, nan) == Wide(1, nan))
print([n] == [n], (n,) == (n,), {1: n} == {1: n})
