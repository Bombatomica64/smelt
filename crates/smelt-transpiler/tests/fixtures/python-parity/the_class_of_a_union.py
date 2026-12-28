class A:
    pass


class B(A):
    pass


for held in [A(), B()]:
    print(type(held).__name__)
mixed: list[int | str | None] = [1, "a", None]
print([type(value).__name__ for value in mixed])


def named(value: A | None) -> str:
    return type(value).__name__


print(named(A()), named(None))
