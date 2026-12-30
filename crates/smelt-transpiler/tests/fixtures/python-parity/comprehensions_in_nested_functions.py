"""A comprehension in a nested function that reads what one of the outer function made."""


def one(n: int) -> list[tuple[str, int, int]]:
    rows = [("a", i, i * 2) for i in range(n)]
    print(len(rows))
    rows = sorted(
        (row for row in rows if row[1] != row[2]),
        key=lambda row: (-abs(row[2] - row[1]), row[0]),
    )
    return rows


def two(n: int) -> list[int]:
    xs = [i for i in range(n)]
    xs = list(x + 1 for x in xs if x)
    return xs


def three(names: list[str]) -> int:
    shared = [name for name in names if name]

    def uses(cause: str) -> int:
        return sum(len(cause) for name in shared) if cause else 0

    rows = [(cause, uses(cause)) for cause in names]
    return sum(row[1] for row in rows)


print(one(3), two(3), three(["a", "bc"]))
