"""Values that fit a container of several types, stored under a key."""


class Animal:
    def __init__(self, name: str) -> None:
        self.name = name


class Dog(Animal):
    pass


class Cat(Animal):
    pass


def narrowed(
    given: Animal | int, pets: dict[str, Dog | Cat], row: list[Dog | Cat]
) -> None:
    if isinstance(given, (Dog, Cat)):
        pets["a"] = given
        row[0] = given
    print(len(pets), row[0].name)


def optional(
    counts: dict[str, int | None],
    ratios: dict[str, float | None],
    pets: dict[str, Animal | None],
    mixed: dict[str, int | str | None],
    count: int | None,
) -> None:
    counts["a"] = count
    counts["b"] = True
    counts["c"] = None
    ratios["a"] = 1.5
    ratios["b"] = 2
    pets["z"] = Dog("z")
    mixed["a"] = "x"
    mixed["b"] = 3
    print(counts["a"], counts["c"], len(ratios), len(pets), mixed)


narrowed(Dog("rex"), {}, [Cat("tom")])
narrowed(3, {}, [Cat("tom")])
optional({}, {}, {}, {}, 4)
