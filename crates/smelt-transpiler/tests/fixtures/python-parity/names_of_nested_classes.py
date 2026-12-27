# The name of a class written in another one is its own, however it is reached.
class Outer:
    class Plain:
        def __init__(self) -> None:
            self.n = 1

    class Other:
        def __init__(self) -> None:
            self.n = 2


def name_of(value: object) -> str:
    return type(value).__name__


print(type(Outer.Plain()).__name__, name_of(Outer.Plain()))
print(type(Outer.Other()).__name__, name_of(Outer.Other()))
values: list[object] = [Outer.Plain(), Outer.Other()]
print([type(value).__name__ for value in values])
