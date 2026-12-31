from dataclasses import dataclass


# A tuple is stored at one whose items take more types.
def text_or_none(x: tuple[int, None] | tuple[int, str]) -> tuple[int, str | None]:
    y: tuple[int, str | None] = x
    return y


def nested(x: tuple[tuple[int, str], int] | tuple[tuple[str, str], int]) -> tuple[tuple[int | str, str], int]:
    y: tuple[tuple[int | str, str], int] = x
    return y


def any_length(x: tuple[int, ...] | tuple[str, int]) -> int:
    y: tuple[int | str, ...] = x
    print(y)
    return len(y)


print(text_or_none((1, None)), text_or_none((2, "q")))
print(nested(((1, "a"), 2)), nested((("z", "a"), 2)))
print(any_length((1, 2, 3)), any_length(("a", 2)))


@dataclass(frozen=True)
class Place:
    at: tuple[int, int] | tuple[str, int]


print(Place((True, 2)) == Place((1, 2)), Place((1, 2)) == Place(("a", 2)))


def same(x: tuple[int, str] | None, y: tuple[int | None, str | None] | None) -> None:
    print(x == y, x != y)


same((1, "a"), (1, "a"))
same((1, "a"), (None, "a"))
same(None, (1, "a"))
same(None, None)
held: set[int | tuple[int | str, float | None]] = {(1, None), 3}
print((1, None) in held, ("1", None) in held, 3 in held, (3, None) in held)


# A test for several classes proves each of them, also those below a member of the union.
class Animal:
    def __init__(self, n: int) -> None:
        self.n = n


class Dog(Animal):
    def bark(self) -> str:
        return f"w{self.n}"


class Puppy(Dog):
    pass


class Cat(Animal):
    pass


def two_below(x: Animal | int) -> str:
    if isinstance(x, (Dog, Cat)):
        y: Dog | Cat = x
        return y.bark() if isinstance(y, Dog) else f"cat {y.n}"
    return "no"


def one_below_and_a_text(x: Animal | str | int) -> str:
    if isinstance(x, (Dog, str)):
        y: Dog | str = x
        return y.bark() if isinstance(y, Dog) else y
    return "no"


print(two_below(Dog(1)), two_below(Puppy(2)), two_below(Cat(3)), two_below(Animal(4)), two_below(5))
print(one_below_and_a_text(Dog(1)), one_below_and_a_text(Puppy(2)), one_below_and_a_text("a"), one_below_and_a_text(Cat(3)), one_below_and_a_text(5))


# What is stored is the object itself.
def grow(x: Animal | int) -> None:
    if isinstance(x, (Dog, Cat)):
        y: Dog | Cat = x
        y.n += 1


dog = Dog(1)
grow(dog)
print(dog.n)
