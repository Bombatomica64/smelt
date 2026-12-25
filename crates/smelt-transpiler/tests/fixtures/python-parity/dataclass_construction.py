import dataclasses
from dataclasses import KW_ONLY, InitVar, dataclass, field


# A check that raises.
@dataclass
class Span:
    low: int
    high: int = 10

    def __post_init__(self) -> None:
        if self.low > self.high:
            raise ValueError(f"{self.low} > {self.high}")


print(Span(1), Span(2, 3))
try:
    print(Span(12))
except ValueError as error:
    print("refused:", error)


# A field the constructor does not take, computed, and one with a default.
@dataclass
class Tile:
    width: int
    height: int
    area: int = field(init=False)
    seen: list[int] = field(default_factory=list, init=False)
    kind: str = field(default="tile", init=False, repr=False)

    def __post_init__(self) -> None:
        self.area = self.width * self.height
        self.seen.append(self.area)


tile = Tile(2, 3)
print(tile, tile.area, tile.kind, Tile(1, 1).seen)


# One that nothing computes.
@dataclass
class Bare:
    name: str
    size: int = field(init=False)


bare = Bare("b")
try:
    print(bare.size)
except AttributeError as error:
    print("unset:", error)
try:
    print(bare)
except AttributeError as error:
    print("unset repr:", error)
bare.size = 4
print(bare, bare.size)


# A value for the constructor alone.
@dataclass
class Account:
    owner: str
    raw: InitVar[str]
    factor: InitVar[int] = 2
    level: int = 1
    balance: int = field(init=False)

    def __post_init__(self, raw: str, factor: int) -> None:
        self.balance = int(raw) * factor


print(
    Account("ann", "21"),
    Account("bob", "4", 10, 5),
    Account("cat", raw="1", level=7).balance,
)


# A dataclass over a dataclass, each with its own `__post_init__`.
@dataclass
class Base:
    name: str
    log: list[str] = field(default_factory=list)
    size: int = 1

    def __post_init__(self) -> None:
        self.log.append(f"base {self.name}")
        self.note()

    def note(self) -> None:
        self.log.append("plain")


@dataclass
class Sub(Base):
    size: int = 5
    extra: str = "e"

    def __post_init__(self) -> None:
        super().__post_init__()
        self.log.append(f"sub {self.size} {self.extra}")

    def note(self) -> None:
        self.log.append("noted")


@dataclass
class Quiet(Base):
    flag: bool = False


class Plain(Base):
    pass


print(Base("a"))
print(Sub("b"), Sub("c", [], 7, extra="x").log)
print(Quiet("d", flag=True))
print(Plain("e"))
print(Sub("f").log is not Sub("f").log)
several: list[Base] = [Base("g"), Sub("h"), Quiet("i"), Plain("j")]
for one in several:
    print(one, one.size)


# A dataclass that adds nothing, and one with no field.
@dataclass
class Same(Span):
    pass


@dataclass
class Empty:
    pass


print(Same(1), Empty())
try:
    Same(20)
except ValueError as error:
    print("same:", error)


# Values by keyword only.
@dataclass
class Marked:
    first: int
    _: KW_ONLY
    second: int = 2
    third: str = dataclasses.field(default="t", repr=False)


@dataclass
class Tagged(Base):
    tag: str = field(kw_only=True)


@dataclass
class Numbered(Marked):
    number: int = 7


print(Marked(1, second=3, third="q"), Marked(1).third)
print(Numbered(1, 5), Numbered(1, 5, second=6))
print(Tagged("k", tag="z"))
