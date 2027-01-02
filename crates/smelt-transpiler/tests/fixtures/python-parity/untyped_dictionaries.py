from typing import Any, Literal


def same(value: Any) -> Any:
    return value


one: dict[None, int] = {None: 1}
two: dict[tuple[int, str], int] = {(1, "a"): 2}
three: dict[bool, str] = {True: "t"}
four: dict[float, str] = {1.5: "f"}
five: dict[int | str, int] = {1: 1, "1": 2}
six: dict[int | None, int] = {None: 1, 3: 2}
seven: dict[frozenset[int], int] = {frozenset([1]): 1}
print(same(one), same(two), same(three), same(four), same(five), same(six), same(seven))
print({None: 1} or "no", two or "no", five or 3, {} or "no")
print(same(one)[None], same(two)[(1, "a")], same(six)[None], same(five)["1"])
eight: dict[bool | None, int] = {True: 1, None: 2}
nine: dict[Literal["a", "b"], int] = {"a": 1}
ten: dict[Literal[1, 2], int] = {2: 1}
print(same(eight), same(nine), same(ten), same(eight)[True], same(nine)["a"], same(ten)[2])
other = one
other[None] = 5
also = eight
also[None] = 6
print(one, eight, one[None], None in one, len(one))
