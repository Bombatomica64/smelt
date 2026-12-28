from collections.abc import Iterator


def up() -> Iterator[int]:
    n = 0
    while True:
        print("at", n)
        yield n
        n += 1


print(any(n > 2 for n in up()), all(n < 1 for n in up()))
