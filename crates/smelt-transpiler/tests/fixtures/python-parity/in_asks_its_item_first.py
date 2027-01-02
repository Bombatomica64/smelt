# `item in container` evaluates the item before the container, whichever runs code.
log: list[str] = []


def item(number: int) -> int:
    log.append("item")
    return number


def made() -> list[int]:
    log.append("container")
    return [1, 2]


def text() -> str:
    log.append("text")
    return "ab"


def told() -> list[str]:
    said = list(log)
    log.clear()
    return said


print(item(1) in made(), told())
print(item(3) not in made(), told())
print(0 < item(1) in made(), told())
print(text() in text() + "c", told())


class Box:
    n: int = 1

    @property
    def items(self) -> list[int]:
        self.n = 7
        return [1, 2]

    @property
    def names(self) -> dict[int, str]:
        self.n = 8
        return {1: "a"}


box = Box()
print(box.n in box.items, box.n)
box.n = 1
print(box.n in box.names, box.n)
box.n = 1
print(box.n not in box.names, box.n)


def rebinds() -> None:
    n = 1

    def bump() -> list[int]:
        nonlocal n
        n = 9
        return [1]

    print(n in bump(), n)
    n = 1
    print(n not in bump(), n)


rebinds()
