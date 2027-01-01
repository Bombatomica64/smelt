from dataclasses import dataclass


@dataclass
class Row:
    qty: int
    name: str


def shown(x: int) -> int:
    print("value", x)
    return x


def strict(x: int) -> int:
    if x > 3:
        raise ValueError(f"no {x}")
    return x


def sums(rows: list[Row], xs: list[int]) -> None:
    print(sum(r.qty for r in rows if r.qty > 2), sum([x * 2 for x in xs]))
    print(sum(x * 10**18 for x in xs), sum(x for x in xs if x > 99))
    print(sum(x * y for x in xs for y in xs if x < y))
    print(sum(1 for r in rows if r.name != "b"), sum(3 for x in xs if x > 2))
    print(sum((x for x in xs), 100), sum(x / 10 for x in [1, 2, *xs]))
    print(sum(shown(x) for x in xs) + sum([shown(x + 1) for x in xs]))


def in_a_loop(xs: list[int]) -> list[int]:
    found: list[int] = []
    for n in xs:
        found.append(sum(x for x in xs if x <= n))
    return found


def kept(xs: list[int]) -> tuple[int, int]:
    doubled = [x * 2 for x in xs]
    return sum(doubled), len(doubled)


def counts(rows: list[Row], xs: list[int]) -> None:
    print(len([x for x in xs if x > 1]), len([r for r in rows if r.qty > 2]))
    print(len([shown(x) for x in xs]), len([x for x in xs if x > 99]))
    found: list[str] = []
    for r in rows:
        found.append(r.name)
        if len(found) > 1:
            break
    print(len(found))


def changes(xs: list[int]) -> int:
    return sum(xs.pop() for _ in range(2)) * 10 + len(xs)


def main() -> None:
    rows = [Row(3, "a"), Row(1, "b"), Row(7, "c")]
    sums(rows, [1, 2, 3, 4])
    sums([], [])
    counts(rows, [1, 2, 3])
    print(in_a_loop([1, 2, 3]), kept([1, 2, 3]), changes([1, 2, 3, 4]))
    try:
        print(sum(strict(x) for x in [1, 5, 2]))
    except ValueError as error:
        print(error)


main()
