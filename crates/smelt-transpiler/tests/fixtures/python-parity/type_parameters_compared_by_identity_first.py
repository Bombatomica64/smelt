"""A container finds the same object before it asks `==`, in a generic body too."""


class Never:
    def __eq__(self, other: object) -> bool:
        return False


class Loud:
    def __init__(self, name: str) -> None:
        self.name = name

    def __eq__(self, other: object) -> bool:
        print("asked", self.name)
        return isinstance(other, Loud)


def same[T](left: T, right: T) -> bool:
    return left == right


def among[T](value: T, values: list[T]) -> bool:
    return value in values


def equal_lists[T](left: list[T], right: list[T]) -> bool:
    return left == right


nan = float("nan")
never = Never()
print(same(nan, nan), among(nan, [nan]), equal_lists([nan], [nan]), same([nan], [nan]))
print(same(never, never), among(never, [never]), equal_lists([never], [never]))
print(same(Loud("left"), Loud("right")), among(Loud("value"), [Loud("item")]))
mixed: list[int | float] = [1, 2.0]
whole: int | float = 1.0
print(among(whole, mixed), same(mixed[1], 2), same(1.5, 1.5))
