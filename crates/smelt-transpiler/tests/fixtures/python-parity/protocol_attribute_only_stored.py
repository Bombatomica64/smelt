from typing import Any, Protocol, runtime_checkable


@runtime_checkable
class Named(Protocol):
    name: str


class Robot:
    def __init__(self, name: str) -> None:
        self.name = name


class Late:
    def rename(self, name: str) -> None:
        self.name = name


class Bare:
    name: str


def tell(value: Any) -> bool:
    return isinstance(value, Named)


print(tell(Robot("r")), tell(Bare()), tell(1))
late = Late()
late.rename("x")
print(tell(late))
