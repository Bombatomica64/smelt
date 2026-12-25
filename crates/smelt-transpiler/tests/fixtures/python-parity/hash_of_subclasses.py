from dataclasses import dataclass


class Name:
    def __init__(self, text: str) -> None:
        self.text = text

    def __eq__(self, other: object) -> bool:
        return isinstance(other, Name) and self.text.lower() == other.text.lower()

    def __hash__(self) -> int:
        return hash(self.text.lower())


class Nick(Name):
    pass


class Other(Name):
    def __init__(self, text: str, n: int) -> None:
        super().__init__(text)
        self.n = n

    def __eq__(self, other: object) -> bool:
        if not isinstance(other, Other):
            return NotImplemented
        return self.n == other.n

    def __hash__(self) -> int:
        return hash(("other", self.n))


@dataclass(frozen=True)
class Edge:
    start: Name
    end: Name
    weight: float = 1.0


class Base:
    pass


class Sub(Base):
    def __init__(self, k: int) -> None:
        self.k = k

    def __eq__(self, other: object) -> bool:
        return isinstance(other, Sub) and other.k == self.k

    def __hash__(self) -> int:
        return self.k


ages: dict[Name, int] = {Name("Ann"): 1, Nick("BOB"): 2, Other("x", 3): 3}
print(ages[Name("ANN")], ages[Name("bob")], ages.get(Other("y", 3)), ages.get(Name("x")))
ages[Nick("ann")] = 10
del ages[Name("bob")]
print(len(ages), [name.text for name in ages], ages.pop(Name("ann")), len(ages))
edges = {Edge(Name("a"), Name("b")), Edge(Name("A"), Name("B")), Edge(Name("a"), Name("b"), 2.0)}
print(len(edges), Edge(Nick("a"), Name("b")) in edges)
mix: set[Base] = {Base(), Base(), Sub(1), Sub(1), Sub(2)}
print(len(mix), Sub(2) in mix)
print(hash(Sub(5)), hash(Edge(Name("a"), Name("b"))) == hash(Edge(Name("A"), Name("b"))), hash(Name("A")) == hash(Name("a")))
groups: dict[tuple[Name, int], list[str]] = {}
for name, n in [(Name("a"), 1), (Name("A"), 1), (Name("a"), 2)]:
    groups.setdefault((name, n), []).append(name.text)
print(list(groups.values()))
print({Name("q"): 1} == {Name("Q"): 1}, {Name("q")} == {Name("Q")}, {Name("q")} | {Name("Q")} == {Name("q")})
