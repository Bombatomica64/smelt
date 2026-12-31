"""`*` in a tuple display, of items that only the run counts."""


def joined(a: tuple[int, ...], b: list[int]) -> tuple[int, ...]:
    return (*a, 0, *b)


def spread(*args: str) -> tuple[str | None, ...]:
    return (None, *args)


def padded(rows: list[list[int]]) -> tuple[list[int], ...]:
    return ([], *rows, [])


def main() -> None:
    print(padded([[1]]), padded([]))
    print(joined((1, 2), [3]), joined((), []), spread("a", "b"), spread())
    xs = [1.5]
    t = (*xs, 2.5)
    xs.append(9)
    print(t, len(t), (*"ab", "c"), (*t,), (*(1, 2), 3), (*{4: 5},))
    k = {"a": 1}.keys()
    print((*k, "b"), hash((*xs,)) == hash((1.5, 9.0)))
    for i in (*range(2), 7):
        print(i, end=" ")
    print()


main()
