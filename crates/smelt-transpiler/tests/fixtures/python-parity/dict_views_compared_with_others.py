"""`d.values()` equals nothing, and `d.keys()` and `d.items()` equal sets, not lists."""

from collections import OrderedDict


class Anything:
    def __eq__(self, other: object) -> bool:
        return True


def named(text: str) -> dict[str, int]:
    print("asked", text)
    return {"a": 1}


def main() -> None:
    d = {"a": 1}
    print(d.values() == d.values(), d.values() != d.values())
    print(named("left").values() == named("right").values())
    print(named("left").values() is not named("right").values())
    print(d.values() == [1], [1] == d.values(), d.values() != [1], d.values() == {1})
    print(d.values() == d.keys(), d.values() == d.items(), d.values() == (1,))
    print(d.keys() == ["a"], ["a"] == d.keys(), d.keys() != ["a"])
    print(d.items() == [("a", 1)], [("a", 1)] == d.items(), d.items() == {("a", 1)})
    print(d.keys() == {"a"}, {"a"} == d.keys(), d.keys() != {"a"}, d.keys() == d)
    print(list(d) == d.keys(), list(d.keys()) == d.keys(), list(d) == list(d.keys()))
    print(sorted(d.values()) == [1], list(d.values()) == list(d.values()))
    print(d.values() is d.values(), d.keys() is d.keys(), d.items() is not d.items())
    print(Anything() == d.values())
    if d.values() == [1] or d.keys() == {"a"} != d.keys():
        print("a view equals a list")
    ordered = OrderedDict(d)
    print(ordered.values() == ordered.values(), ordered.keys() == ["a"])
    print(ordered.keys() == d.keys(), ordered.values() is ordered.values())


main()
