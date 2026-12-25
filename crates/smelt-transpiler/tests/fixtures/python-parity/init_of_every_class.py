from dataclasses import dataclass, field


# An exception whose constructor calls what a subclass overrides.
class Failure(Exception):
    def __init__(self, code: int) -> None:
        super().__init__(self.text(code))
        self.code = code

    def text(self, code: int) -> str:
        return f"failure {code}"


class Late(Failure):
    def text(self, code: int) -> str:
        return f"late {code}"


class Later(Late):
    def __init__(self) -> None:
        super().__init__(9)
        self.extra: str = self.text(1)


failures: list[Failure] = [Failure(1), Late(2), Later()]
for failure in failures:
    try:
        raise failure
    except Late as late:
        print("late:", late, late.code, late.args)
    except Failure as other:
        print("other:", other, repr(other), other.args)


# One that keeps its arguments.
class Kept(Exception):
    def __init__(self, name: str, size: int = 2) -> None:
        self.shown: str = self.show(name) * size

    def show(self, name: str) -> str:
        return name


class Loud(Kept):
    def show(self, name: str) -> str:
        return name.upper()


kepts: list[Kept] = [Kept("a"), Loud("b", 3)]
for kept in kepts:
    print(kept.shown, kept.args, kept)


# A dataclass's generated constructor ends in `__post_init__`.
@dataclass
class Config:
    size: int
    names: list[str] = field(default_factory=list)
    area: int = 0

    def __post_init__(self) -> None:
        self.area = self.size * self.size
        self.check()

    def check(self) -> None:
        self.names.append(f"config {self.size}")


class Strict(Config):
    def check(self) -> None:
        self.names.append(f"strict {self.area}")


class Named(Config):
    def __init__(self, name: str) -> None:
        super().__init__(3, [name])

    def check(self) -> None:
        self.names.append("named")


print(Config(1), Config(2, ["x"]).names)
print(Strict(2).names, Strict(4, area=7).area)
print(Named("n").names, Named("n").area)


@dataclass
class Alone:
    low: int
    high: int

    def __post_init__(self) -> None:
        if self.low > self.high:
            raise ValueError(f"{self.low} > {self.high}")


print(Alone(1, 2))
try:
    Alone(3, 2)
except ValueError as error:
    print(error)
