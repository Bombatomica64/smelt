"""Lambdas and functions given to `*args` of a callable type."""

from collections.abc import Callable


def reason(*names: str) -> Callable[[dict], bool]:
    return lambda origin: origin["reason"] in names


def both(*tests: Callable[[dict], bool]) -> Callable[[dict], bool]:
    return lambda origin: all(test(origin) for test in tests)


CAUSES: list[tuple[Callable[[dict], bool], str]] = [
    (both(reason("a"), lambda o: o["subject"].split("<")[0] == "F"), "x"),
    (reason("b"), "y"),
]


def cause(origin: dict) -> str:
    for test, name in CAUSES:
        if test(origin):
            return name
    return "none"


print(
    cause({"reason": "a", "subject": "F<x>"}),
    cause({"reason": "b"}),
    cause({"reason": "c"}),
)


def is_a(origin: dict) -> bool:
    return origin["reason"] == "a"


print(
    both(is_a, reason("a", "z"))({"reason": "a"}),
    both(is_a)({"reason": "z"}),
    both()({}),
)
more = [reason("a"), is_a]
print(both(*more)({"reason": "a"}))
