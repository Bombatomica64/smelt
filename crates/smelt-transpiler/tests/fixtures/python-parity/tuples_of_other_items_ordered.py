def show(a: tuple[float, int], b: tuple[int, int]) -> None:
    print(a < b, a <= b, a > b, a >= b, a == b)
    print(b < a, b <= a, b > a, b >= a)


def beside_written_tuples() -> None:
    whole: tuple[float, ...] = (2.0**53,)
    print(
        whole == (2**53 + 1,),
        whole != (2**53 + 1,),
        whole < (2**53 + 1,),
        whole >= (2**53 + 1,),
    )
    print(
        whole == (2**53,), whole < (2**53, 1), (1, 2.5) < whole, () < whole, whole < ()
    )
    words: tuple[str, ...] = ("a",)
    print(words < ("a", "b"), words <= ("a",), ("b",) > words)
    flags: tuple[int, ...] = (1, 0)
    print(flags < (True, True), flags == (True, False), (True,) < flags)


def main() -> None:
    show((1.0, 2), (1, 3))
    show((1.0, 3), (1, 3))
    show((2.0**53, 0), (2**53 + 1, 0))
    show((float("nan"), 0), (1, 0))
    big: tuple[int, ...] = (2**53 + 1,)
    whole: tuple[float, ...] = (2.0**53,)
    print(big > whole, big < whole, whole < big, big >= whole)
    print(
        (1, (2.5, "a")) < (1, (2, "b")),
        (1, 2) < (1, 2, 3),
        (1, 2, 3) <= (1, 2),
        (True, 1) < (1, 2),
    )
    rows: tuple[tuple[int, float], ...] = ((1, 2.0),)
    others: tuple[tuple[float, int], ...] = ((1.0, 2), (1.0, 4))
    print(
        rows < others,
        rows >= others,
        others <= rows,
        big[:0] < whole,
        whole[:0] >= big[:0],
    )
    mixed: tuple[int | float, str] = (2, "a")
    print(mixed < (2.5, "a"), (1, "b") < mixed)


main()
beside_written_tuples()
