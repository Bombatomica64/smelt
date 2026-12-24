def flags() -> tuple[bool, bool]:
    return (True, False)


def ints() -> tuple[int, int]:
    return flags()


def maybe(on: bool) -> bool | None:
    return True if on else None


class Pair:
    def __init__(self) -> None:
        self.both: tuple[int, int] = flags()


def calls() -> int:
    print("called")
    return True


def main() -> None:
    xs: list[int] = [5]
    xs.extend([True])
    seen = [2 > 1, 1 > 2]
    xs.extend(seen)
    xs += seen
    print(xs, sum(xs), ints(), Pair().both)
    n: int | None = maybe(True)
    print(n, maybe(False))
    print(
        calls() is True,
        calls() is not True,
        xs[0] is True,
        xs[1] is True,
        xs[3] is False,
    )
    nested: tuple[tuple[int, str], int] = ((True, "a"), 3)
    print(nested)
    p, q = nested[0]
    print(p, q)
    b: int | bool = True
    print(b)


main()
