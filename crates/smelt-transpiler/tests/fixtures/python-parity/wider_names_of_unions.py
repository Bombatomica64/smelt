"""Which class an item of a list of a union is, where the list has a wider name."""

from typing import Any


def lend(names: Any) -> Any:
    return names


first: list[int | str] = ["a", 1]
got: list[int | str | None] = lend(first)
print(sum(1 for c in first if isinstance(c, str)), len(got))
for item in first:
    print(isinstance(item, int), item)
