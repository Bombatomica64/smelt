"""A `dict` that the caller gives keeps its class.

A nested function has a variable of the same name, which holds a `Counter`.
"""

from collections import Counter, OrderedDict


def keep(given: dict[str, int]) -> dict[str, int]:
    def letters(text: str) -> int:
        given: dict[str, int] = Counter(text)
        print(given)
        return len(given)

    given["letters"] = letters("abca")
    return given


def named(*, given: dict[str, int]) -> dict[str, int]:
    def ordered() -> None:
        given: dict[str, int] = OrderedDict()
        given["first"] = 1
        print(given)

    ordered()
    return given


def main() -> None:
    plain = {"z": 5}
    answer = keep(plain)
    answer["z"] += 1
    print(answer, plain, plain is answer)
    print(named(given=plain), len(plain))


main()
