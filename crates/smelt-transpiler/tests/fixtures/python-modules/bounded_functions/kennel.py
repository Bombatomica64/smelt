from animals import Dog, label


class Cat:
    def __init__(self) -> None:
        self.name = "cat"

    def rename(self, to: str) -> str:
        self.name, old = to, self.name
        return old


def visit() -> str:
    cat = label(Cat())
    dog = label(Dog("rex"))
    return cat.rename("tom") + " " + dog.rename("max") + " " + cat.name + " " + dog.name
