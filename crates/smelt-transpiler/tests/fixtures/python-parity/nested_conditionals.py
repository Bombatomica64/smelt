class Cat:
    def __init__(self, name: str) -> None:
        self.name = name


class Dog:
    def __init__(self) -> None:
        self.name = "dog"


def pet(kind: int) -> Cat | Dog | None:
    return Cat("cat") if kind == 0 else Dog() if kind == 1 else None


def none_first(kind: int) -> Cat | Dog | None:
    return (None if kind == 0 else Cat("first")) if kind < 2 else Dog()


def both(kind: int) -> Cat | Dog | None:
    return (Cat("left") if kind == 0 else None) if kind < 2 else (Dog() if kind == 2 else None)


def word(kind: int) -> int | str | None:
    found = kind * 10 if kind == 0 else "one" if kind == 1 else None
    return found


def name(x: Cat | Dog | None) -> str:
    return "none" if x is None else x.name


def text(x: int | str | None) -> str:
    if x is None:
        return "none"
    if isinstance(x, str):
        return "str " + x
    return "int " + str(x + 1)


for kind in range(4):
    print(name(pet(kind)), name(none_first(kind)), name(both(kind)), text(word(kind)))
