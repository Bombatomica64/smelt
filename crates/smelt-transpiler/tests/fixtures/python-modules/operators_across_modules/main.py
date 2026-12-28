from money import Money, Tax


class Tip:
    def __init__(self, share: int) -> None:
        self.share = share

    def __radd__(self, other: object) -> Money:
        if isinstance(other, Money):
            return Money(other.cents + other.cents // self.share)
        return NotImplemented


def main() -> None:
    a = Money(10)
    print(a + a, a + Tip(5), a + Tax(1), Tax(1) + a, sum([a, Tax(3)], Money(0)))
    print(sorted([a, Money(3)]), a < Money(11))
    a += Tip(2)
    print(a)
    try:
        print(a < 3)
    except TypeError as error:
        print(error)


main()
