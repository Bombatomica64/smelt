"""A store that the typed attribute of the class cannot hold raises."""

from typing import Any


class P:
    def __init__(self, n: int) -> None:
        self.n = n


p = P(1)
a: Any = p
try:
    a.other = 3
    print(a.other)
except AttributeError as error:
    print("attribute", error)
try:
    a.n = "text"
    print(a.n)
except TypeError as error:
    print("type", error)
print(p.n)
