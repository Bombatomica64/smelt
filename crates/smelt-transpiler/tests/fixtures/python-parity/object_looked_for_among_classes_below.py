class Animal:
    def __init__(self, n: int) -> None:
        self.n = n


class Dog(Animal):
    pass


class Cat(Animal):
    pass


def f(x: Animal | int, xs: list[Dog | Cat]) -> None:
    print(x in xs)


a = Dog(1)
f(a, [a])
f(3, [a])
