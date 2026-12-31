# A union that no arm says how to convert: the value itself is asked which one it is.
from collections.abc import Sequence

table: dict[str, Sequence[int | str]] = {}


class Counter:
    def count(self, given: Sequence[int | str]) -> int:
        return len(given)


class Teller:
    def count(self, given: Sequence[int | str]) -> int:
        print("tells", given)
        return -1


def shared(x: list[int] | list[str], by: Counter | Teller) -> None:
    seen: dict[str, Sequence[int | str]] = {}
    seen["a"] = x
    table["b"] = x
    print(seen, table, len(seen["a"]), by.count(x))


shared([1], Counter())
shared(["a", "b"], Teller())
