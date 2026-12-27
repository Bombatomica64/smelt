def outer[T](item: T, n: int) -> tuple[list[str], int]:
    def inner[T](held: T) -> list[T]:
        def deep[U](first: T, second: U) -> tuple[T, U]:
            return (first, second)

        return [deep(held, n)[0]]

    return inner("s"), len(inner(item))


def twin[T](item: T) -> str:
    def shown[T](held: T) -> str:
        return f"{held}/{item}"

    return shown("s") + shown("t")


print(outer(4, 2), twin(5))


def layered[T](item: T, others: list[T]) -> str:
    def shown[T](held: T, more: list[T]) -> str:
        def again[T](last: T) -> list[T]:
            return [last]

        kept: list[T] = [held, *more]
        return f"{len(kept)}{again(3)[0]}{len(others)}"

    return shown("s", ["t"]) + shown(1.5, [])


print(layered(True, [False]))
