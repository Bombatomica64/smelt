def kind(value: object) -> str:
    match value:
        case bool(flag):
            return f"bool {flag}"
        case int(n) if n > 10:
            return f"big {n}"
        case int() as n:
            return f"int {n + 1}"
        case float(x):
            return f"float {x * 2}"
        case str("a" | "b"):
            return "letter"
        case str(text):
            return f"text {text.upper()}"
        case list():
            return "list"
        case dict():
            return "dict"
        case set() | tuple():
            return "other container"
        case _:
            return "?"


def typed(value: int | str | list[int] | None) -> str:
    match value:
        case int(n):
            return f"{n + 1}"
        case str() as text:
            return text.upper()
        case list(items):
            return f"{sum(items)}"
        case None:
            return "none"


def either(value: int | str | float) -> str:
    match value:
        case int() | str() as found:
            return f"{found!r}"
        case float():
            return "float"


def parsed(row: tuple[object, object]) -> str:
    match row:
        case (str(name), int(count)):
            return f"{name}={count}"
        case (str(name), _):
            return f"{name}?"
        case _:
            return "bad"


def known(value: str) -> str:
    match value:
        case str(text) if text:
            return text
        case _:
            return "empty"


for item in [True, 11, 3, 1.5, "a", "c", [1], {1: 2}, {1}, (1,), None]:
    print(kind(item))
print(typed(1), typed("x"), typed([1, 2]), typed(None))
print(either(1), either("a"), either(1.5), either(True))
print(parsed(("a", 1)), parsed(("a", "b")), parsed((1, 1)))
print(known("a"), known(""))
