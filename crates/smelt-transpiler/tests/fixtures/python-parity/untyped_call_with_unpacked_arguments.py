from typing import Any


def plus(a: int, b: int = 2) -> int:
    return a + b


# The only call that asks how `plus` binds what it is passed.
def call(f: Any, items: list[int], names: dict[str, int]) -> Any:
    return f(*items, **names)


print(call(plus, [1], {}), call(plus, [1, 5], {}), call(plus, [1], {"b": 7}))
