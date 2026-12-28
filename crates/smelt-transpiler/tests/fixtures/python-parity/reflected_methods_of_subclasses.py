"""The reflected method of a subclass is asked first when it is another one."""

from typing import Any


class Base:
    def __add__(self, other: object) -> str:
        return "Base.add"

    def __radd__(self, other: object) -> str:
        return "Base.radd"

    def __sub__(self, other: object) -> str:
        return "Base.sub"

    def __iadd__(self, other: object) -> str:
        return "Base.iadd"

    def __mul__(self, other: object) -> str:
        return "Base.mul"

    def __imul__(self, other: object) -> str:
        return "Base.imul"


class Middle(Base):
    def __radd__(self, other: object) -> str:
        return "Middle.radd"

    def __rsub__(self, other: object) -> str:
        return "Middle.rsub"

    def __rmul__(self, other: object) -> str:
        return "Middle.rmul"


class Leaf(Middle):
    def __rsub__(self, other: object) -> str:
        return "Leaf.rsub"


class Plain(Base):
    pass


class Other:
    def __radd__(self, other: object) -> str:
        return "Other.radd"


def operators(left: Any, right: Any) -> None:
    print(left + right, left - right, left * right)


def main() -> None:
    base: Any = Base()
    middle: Any = Middle()
    leaf: Any = Leaf()
    plain: Any = Plain()
    other: Any = Other()
    operators(base, middle)
    operators(base, leaf)
    operators(middle, leaf)
    operators(leaf, base)
    operators(base, plain)
    operators(plain, middle)
    print(base + other, 1 + middle, base + base, middle + middle)
    total: Any = base
    total += middle
    print(total)
    product: Any = base
    product *= leaf
    print(product)
    print(base - middle, Base() + base, base + Middle())


main()
