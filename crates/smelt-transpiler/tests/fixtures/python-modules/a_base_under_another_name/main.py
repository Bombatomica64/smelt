from dataclasses import dataclass

from a import Order as Base
from a import Refused as BaseRefused


@dataclass
class Later(Base):
    size: int = 0

    def total(self) -> int:
        return self.size + len(self.parts)

    def name(self) -> str:
        return "later " + super().name()


class Worse(BaseRefused):
    pass


def shown(order: Base) -> str:
    return (
        order.name() + " " + type(order).__name__ + " " + str(isinstance(order, Later))
    )


print(
    Later("a", ["b"], 2).total(),
    Later("a", [], 1),
    shown(Later("b", [])),
    shown(Base("c", [])),
)
try:
    raise Worse("w")
except BaseRefused as error:
    print(repr(error), type(error).__name__)
