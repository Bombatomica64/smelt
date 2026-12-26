from animals import Dog, Named, label
from kennel import Cat, visit


class Fish:
    def __init__(self) -> None:
        self.name = "fish"

    def rename(self, to: str) -> str:
        return to


def never[A: Named](a: A, times: int) -> list[A]:
    return [a for _ in range(times) if a.name != "none"]


print(visit())
print(label(Fish()).rename("wet"), label(Cat()).name, label(Dog("d")).name)
