from collections.abc import Iterator


def halves(top: int) -> Iterator[float]:
    for n in range(top):
        yield n / 2


def first(rows: list[float]) -> float:
    return next((r for r in rows if r > 1), 0)


def main() -> None:
    source = halves(2)
    x = next(source, 0)
    y = next(source, -1)
    z = next(source, 0)
    print(x, y, z, x + y, z + 1, f"{z:.1f}", max(x, z), first([2.5]), first([]) == 0)
    total = 0.0
    total += next(source, 0)
    print(total, next(iter([[1.5]]), []), next(iter({"a": 1.5}.items()), ("", 0)))


main()
