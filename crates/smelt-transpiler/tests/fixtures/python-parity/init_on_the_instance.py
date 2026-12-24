"""A base's `__init__` runs on the instance being made, whatever its class."""

from abc import ABC, abstractmethod
from collections.abc import Callable
from enum import Enum


class Registry:
    def __init__(self) -> None:
        self.seen: list["Widget"] = []


registry = Registry()


class Widget:
    kind: str = "widget"

    def __init__(self, name: str) -> None:
        self.name = name
        self.size: int = self.default_size()
        registry.seen.append(self)
        print("made", type(self).__name__, self.label, isinstance(self, Button))

    def default_size(self) -> int:
        return 1

    @property
    def label(self) -> str:
        return f"{self.kind}:{self.name}"


class Button(Widget):
    kind: str = "button"

    def default_size(self) -> int:
        return 5


class Big(Button):
    def __init__(self, scale: int, name: str) -> None:
        self.scale = scale
        super().__init__(name)
        self.size += 1

    def default_size(self) -> int:
        return super().default_size() * self.scale

    @property
    def label(self) -> str:
        return "big " + self.name


items: list[Widget] = [Widget("a"), Button("b"), Big(3, "c")]
print([widget.size for widget in items])
items[2].size = 100
print([widget.size for widget in registry.seen], registry.seen[2] is items[2])


class Step(ABC):
    """The constructor calls a method only the subclasses have."""

    def __init__(self, n: int) -> None:
        self.n = n
        self.setup()

    @abstractmethod
    def setup(self) -> None: ...


class Double(Step):
    value: int

    def setup(self) -> None:
        self.value = self.n * 2


class Named(Step):
    def __init__(self, n: int, name: str = "x") -> None:
        super().__init__(n + 1)
        self.name = name

    def setup(self) -> None:
        print("setup", self.n)


print(Double(4).value)
named = Named(1)
print(named.n, named.name, Named(2, name="y").name)


class Late(Step):
    """The method reads what the constructor stores only afterwards."""

    def __init__(self, n: int, extra: int) -> None:
        super().__init__(n)
        self.extra = extra

    def setup(self) -> None:
        print("late", self.extra)


class Raising(Step):
    def setup(self) -> None:
        raise ValueError(f"no setup {self.n}")


try:
    Late(1, 2)
except AttributeError as error:
    print("AttributeError:", error)
try:
    Raising(3)
except ValueError as error:
    print("ValueError:", error)


class Color(Enum):
    RED = 1
    BLUE = 2


class Engine:
    def __init__(self, power: int) -> None:
        self.power = power


class Vehicle:
    """Attributes of types that have no value of their own to start from."""

    def __init__(
        self, engine: Engine, paint: Color, report: Callable[[str], None]
    ) -> None:
        self.engine = engine
        self.paint = paint
        self.report = report
        self.parts: dict[str, Engine] = {}
        self.pair: tuple[Engine, int] = (engine, 1)
        self.assemble()

    def assemble(self) -> None:
        self.report("vehicle")


class Truck(Vehicle):
    def assemble(self) -> None:
        self.parts["spare"] = Engine(self.engine.power * 2)
        self.report(f"truck {self.paint.name} {len(self.parts)}")


def log(line: str) -> None:
    print("log", line)


truck = Truck(Engine(4), Color.BLUE, log)
plain = Vehicle(Engine(1), Color.RED, log)
print(truck.parts["spare"].power, truck.pair[0] is truck.engine, len(plain.parts))


class Shown:
    """A plain method reached with `super()` that asks for the class."""

    def show(self) -> None:
        print(self.rank(), type(self).__name__)

    def rank(self) -> int:
        return 1


class Middle(Shown):
    def rank(self) -> int:
        return 5


class Last(Middle):
    def show(self) -> None:
        super().show()

    def rank(self) -> int:
        return super().rank() * 2


Last().show()
Middle().show()
