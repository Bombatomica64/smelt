import json
from enum import IntEnum
from typing import Any, NamedTuple
class P(NamedTuple):
    a: int
    b: str
class Q(NamedTuple):
    p: P
    xs: list[int]
class L(IntEnum):
    ONE = 1
def text(x: Any) -> str:
    return json.dumps(x)
def indented(x: Any) -> str:
    return json.dumps(x, indent=2)
def bad(x: Any) -> None:
    try:
        print(json.dumps(x))
    except TypeError as e:
        print("TypeError", e)
def main() -> None:
    print(text(P(1, "x")), text([P(1, "x")]), text({"k": P(2, "y")}), text((1, 2)), text([1]))
    print(text(Q(P(1, "z"), [1, 2])), json.dumps(Q(P(1, "z"), [1, 2])), text(L.ONE))
    print(indented(P(1, "x")))
    bad({1, 2})
    bad(range(3))
main()
