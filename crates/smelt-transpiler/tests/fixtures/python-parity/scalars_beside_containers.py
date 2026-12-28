def literal(value: str | int | tuple[str, int]) -> str:
    match value:
        case "a" | 1:
            return "listed"
        case _:
            return "none"


def equal(value: str | int | tuple[str, int]) -> str:
    return f"{value == 1} {value!r}"


def plain(value: str | int) -> str:
    match value:
        case 1:
            return "one"
        case _:
            return "none"


print(literal(True), equal(True), plain(True))
for v in ("a", 1, True):
    print(literal(v), equal(v), plain(v))
