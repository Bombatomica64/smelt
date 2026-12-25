from dataclasses import dataclass
from typing import Self


class Model:
    kind: str = "model"
    count: int = 0

    def __init__(self, name: str) -> None:
        self.name = name

    @classmethod
    def create(cls, name: str, *, upper: bool = False) -> "Model":
        cls.count += 1
        return cls(name.upper() if upper else name)

    @classmethod
    def parse(cls, text: str) -> Self:
        head, _, _ = text.partition(":")
        return cls(head)

    @classmethod
    def table(cls) -> str:
        return cls.kind + "s"

    @classmethod
    def both(cls) -> str:
        return f"{cls.table()} {cls.rank()}"

    @staticmethod
    def rank() -> int:
        return 1

    def show(self) -> str:
        return f"{self.kind} {self.name} {self.both()}"


class User(Model):
    kind = "user"

    @staticmethod
    def rank() -> int:
        return 2


class Admin(User):
    kind = "admin"

    def show(self) -> str:
        return "admin " + super().show()


a, b, c = Model.create("a"), User.create("b", upper=True), Admin.create("c")
for made in (a, b, c):
    print(made.show())
print(Model.count, User.count, Admin.count)
print(User.parse("x:y").show(), Admin.parse("z").show(), Model.table(), Admin.table(), User.both())


@dataclass
class Point:
    x: int
    y: int = 0

    @classmethod
    def origin(cls) -> Self:
        return cls(0)


@dataclass
class Named(Point):
    name: str = "n"


print(Point.origin(), Named.origin())
held: Model = c
print(held.create("q").show(), type(held).table(), held.__class__.both(), type(a).rank())
