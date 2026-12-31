from dataclasses import dataclass


@dataclass(order=True)
class V:
    n: int


def main() -> None:
    a, b = (1, V(2)), (1, V(3))
    print(a < b, a >= b, a == b, (V(1), 2) <= (V(1), 1))
    x: list[tuple[int, int | None]] = [(1, None), (1, 2)]
    try:
        print(sorted(x))
    except TypeError as error:
        print(error)
    print((2, None) > (1, None), [V(1)] < [V(2)], [(1, V(3))] < [(1, V(2))])


main()
