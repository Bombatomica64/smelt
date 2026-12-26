"""`a < b` of instances whose classes say, when the program runs, which one is
asked: the right one first when its class is below that of the left one."""

from typing import Any, Protocol


class Ordered(Protocol):
    def __lt__(self, other: Any, /) -> bool: ...


class Dog:
    def __init__(self, name: str, age: int) -> None:
        self.name = name
        self.age = age

    def __lt__(self, other: "Dog") -> bool:
        print("  dog lt", self.name, other.name)
        return self.age < other.age


class Puppy(Dog):
    def __gt__(self, other: Dog) -> bool:
        print("  puppy gt", self.name, other.name)
        return self.age > other.age


class Newborn(Puppy):
    """Inherits the method that is asked first."""


class Kitten(Dog):
    def __gt__(self, other: Dog) -> bool:
        print("  kitten gt", self.name, other.name)
        return self.age >= other.age


class Hound(Dog):
    """Has no method of its own."""


def compare(a: Dog, b: Dog) -> bool:
    return a < b


def made(dog: Dog) -> Dog:
    print("  made", dog.name)
    return dog


def every_pair() -> None:
    dogs: list[Dog] = [Dog("d", 1), Puppy("p", 2), Newborn("n", 3), Kitten("k", 3), Hound("h", 4)]
    for left in dogs:
        for right in dogs:
            print(left.name, right.name, compare(left, right))


def known_classes(dog: Dog, puppy: Puppy, newborn: Newborn) -> None:
    print(dog < puppy, puppy < dog, puppy < newborn, newborn < puppy)


def older[D: Dog](a: D, b: D) -> D:
    return b if a < b else a


def first[T: Ordered](a: T, b: T) -> T:
    return a if a < b else b


def through_a_bound() -> None:
    puppy: Dog = Puppy("p", 9)
    dog: Dog = Dog("d", 1)
    print(older(Puppy("a", 5), Puppy("b", 2)).name)
    print(older(dog, puppy).name, older(puppy, dog).name)
    print(first(dog, puppy).name, first(puppy, dog).name)
    print(first(puppy, Newborn("n", 3)).name)
    print(first(3, 2), first("a", "b"))


class Version:
    """Both orders, and a subclass that writes neither."""

    def __init__(self, number: int) -> None:
        self.number = number

    def __lt__(self, other: "Version") -> bool:
        print("  lt", self.number)
        return self.number < other.number

    def __le__(self, other: "Version") -> bool:
        print("  le", self.number)
        return self.number <= other.number

    def __gt__(self, other: "Version") -> bool:
        print("  gt", self.number)
        return self.number > other.number

    def __ge__(self, other: "Version") -> bool:
        print("  ge", self.number)
        return self.number >= other.number


class Beta(Version):
    pass


def all_orders(a: Version, b: Version) -> None:
    print(a < b, a <= b, a > b, a >= b)


def sorted_versions() -> None:
    versions: list[Version] = [Beta(3), Version(1), Beta(2)]
    print([version.number for version in sorted(versions)])
    print(min(versions).number, max(versions).number)


class Tag:
    def __init__(self, text: str) -> None:
        self.text = text

    def __eq__(self, other: object) -> bool:
        print("  tag eq", self.text)
        return isinstance(other, Tag) and self.text == other.text

    def __ne__(self, other: object) -> bool:
        print("  tag ne", self.text)
        return not (isinstance(other, Tag) and self.text == other.text)


class Label(Tag):
    def __ne__(self, other: object) -> bool:
        print("  label ne", self.text)
        return not (isinstance(other, Tag) and self.text == other.text)


def differ(a: Tag, b: Tag) -> None:
    print(a != b, a == b)


def of_no_static_type(a: Any, b: Any) -> None:
    print(a < b)


every_pair()
known_classes(Dog("d", 1), Puppy("p", 2), Newborn("n", 3))
known_classes(Puppy("q", 1), Newborn("m", 2), Newborn("n", 3))
print(made(Dog("one", 1)) < made(Puppy("two", 2)))
print(made(Puppy("one", 1)) < made(Puppy("two", 2)))
through_a_bound()
all_orders(Version(1), Beta(2))
all_orders(Beta(1), Beta(2))
all_orders(Beta(1), Version(1))
sorted_versions()
differ(Tag("t"), Label("l"))
differ(Label("t"), Label("l"))
differ(Label("t"), Tag("t"))
of_no_static_type(Version(1), Beta(2))
of_no_static_type(Beta(1), Version(2))
mixed: list[Any] = [Version(1), Beta(2), "text", 3]
print(mixed[0] < mixed[1], mixed[1] < mixed[0], mixed[1] >= mixed[1])
