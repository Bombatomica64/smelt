"""A call of a value of type `Any` binds its arguments as the function it holds does."""

from dataclasses import dataclass
from typing import Any


@dataclass
class Greeter:
    word: str

    def __call__(self, name: str, *rest: int, loud: bool = False, **more: int) -> str:
        text = f"{self.word} {name} {rest} {more}"
        return text.upper() if loud else text

    def greet(self, name: str = "you", times: int = 1) -> str:
        return " ".join([self.word, name] * times)


def add(a: int, b: int = 2, *, c: int = 0) -> int:
    return a * 100 + b * 10 + c


def many(*items: int, **named: str) -> str:
    return f"{items} {named}"


def attempt(function: Any, *args: Any, **named: Any) -> None:
    try:
        print(function(*args, **named))
    except TypeError as error:
        print("TypeError", error)


attempt(add, 1)
attempt(add, 1, 2, c=3)
attempt(add, b=1, a=2)
attempt(add)
attempt(add, 1, 2, 3)
attempt(add, 1, a=2)
attempt(add, 1, z=2)
attempt(many, 1, 2, x="y")
attempt(Greeter("hi"), "bob", 1, 2, loud=True, z=1)
attempt(Greeter("hi"))
attempt(lambda x, y=5: x + y, 1)
attempt(lambda x, y=5: x + y, 1, y=2)
g: Any = Greeter("yo")
numbers = [1, 2]
options: dict[str, Any] = {"loud": True}
print(g("ann", *numbers, **options))
print(g.greet(*["bo"], **{"times": 2}))
f: Any = add
try:
    print(f(1, b=2, **{"b": 3}))
except TypeError as error:
    print(error)


def outer(k: int) -> Any:
    def inner(a: int, b: int = 1) -> int:
        return (a + b) * k

    return inner


print(outer(3)(1), outer(3)(1, b=4), outer(2)(b=1, a=2))
handlers: dict[str, Any] = {"add": add, "many": many}
print(handlers["add"](1, c=9), handlers["many"](x="q"))
