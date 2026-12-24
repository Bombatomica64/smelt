"""An `int` or a `bool` looked up among `float` keys finds the key it equals."""


def by_int(names: dict[float, str], n: int) -> str:
    try:
        return names[n]
    except KeyError as error:
        return f"missing {error}"


def by_flag(names: dict[float, str], flag: bool) -> str:
    try:
        return names[flag]
    except KeyError as error:
        return f"missing {error}"


def by_number(names: dict[float, str], x: int | float) -> str:
    try:
        return names[x]
    except KeyError as error:
        return f"missing {error}"


def by_pair(names: dict[tuple[float, str], str], pair: tuple[int, str]) -> str:
    try:
        return names[pair]
    except KeyError as error:
        return f"missing {error}"


def by_optional(names: dict[float | None, str], n: int | None) -> str:
    try:
        return names[n]
    except KeyError as error:
        return f"missing {error}"


def ask(n: int) -> int:
    print("asked", n)
    return n


def lookups() -> None:
    names: dict[float, str] = {2.0**53: "big", 1.0: "one", -0.0: "zero", 2.5: "half", 1e300: "huge"}
    for n in [1, 0, 2, 2**53, 2**53 + 1, 2**53 - 1, -(2**53), int(1e300), int(1e300) + 1, 10**400]:
        print(by_int(names, n))
    print(by_flag(names, True), by_flag(names, False), by_flag({2.0: "two"}, True))
    print(names[1], names[True], names[ask(0)])
    print(by_number(names, 2**53 + 1), by_number(names, 2**53), by_number(names, 2.5), by_number(names, 7.5))


def pairs() -> None:
    names: dict[tuple[float, str], str] = {(2.0**53, "a"): "big", (1.0, "b"): "one"}
    print(by_pair(names, (2**53, "a")), by_pair(names, (2**53 + 1, "a")))
    print(by_pair(names, (1, "b")), by_pair(names, (1, "a")))
    n = 2**53
    print(names[(n, "a")])


def optionals() -> None:
    names: dict[float | None, str] = {None: "none", 2.0**53: "big"}
    print(by_optional(names, None), by_optional(names, 2**53), by_optional(names, 2**53 + 1))


def updates() -> None:
    counts: dict[float, int] = {2.0**53: 1, 1.0: 1}
    counts[2**53] += 1
    counts[ask(1)] += 5
    counts[True] += 1
    try:
        counts[2**53 + 1] += 1
        print("updated")
    except KeyError as error:
        print("missing", error)
    print(counts[2**53], counts[1.0], len(counts))
    places: dict[tuple[float, str], int] = {(1.0, "a"): 1}
    pair = (1, "a")
    places[pair] += 1
    print(places[pair], len(places))


class Table:
    def __init__(self) -> None:
        self.counts: dict[float, int] = {1.0: 1}
        self.key = 1

    def replace(self) -> int:
        self.counts = {1.0: 100, 7.0: 700}
        self.key = 7
        return 10


def table(counts: dict[float, int]) -> dict[float, int]:
    print("table")
    return counts


def update_order() -> None:
    # The item is read, and the new value computed, before the key is stored.
    huge = 10**400
    counts: dict[float, int] = {1.0: 1}
    pairs: dict[tuple[float, str], int] = {(1.0, "a"): 1}
    options: dict[float | None, int] = {None: 1}
    lists: dict[float, list[int]] = {1.0: [1]}
    sets: dict[float, set[int]] = {1.0: {1}}
    try:
        table(counts)[huge] += ask(3)
    except KeyError:
        print("no such count")
    try:
        pairs[(huge, "a")] += ask(4)
    except KeyError:
        print("no such pair")
    maybe: int | None = huge
    try:
        options[maybe] += ask(5)
    except KeyError:
        print("no such option")
    try:
        lists[huge] += [ask(6)]
    except KeyError:
        print("no such list")
    try:
        lists[huge] *= ask(2)
    except KeyError:
        print("no such list")
    try:
        sets[huge] |= {ask(7)}
    except KeyError:
        print("no such set")
    table(counts)[ask(1)] += ask(3)
    one = 1
    lists[one] += [ask(6)]
    lists[one] *= 2
    sets[one] |= {ask(7)}
    print(counts, lists, sorted(sets[1.0]), len(pairs), len(options))
    # The store goes to the dict and the key that were read.
    held = Table()
    first = held.counts
    held.counts[held.key] += held.replace()
    print(first, held.counts, held.key)


def main() -> None:
    lookups()
    pairs()
    optionals()
    updates()
    update_order()


main()
