def word(value: int | str | list[int]) -> str:
    match value:
        case str("a"):
            return "first"
        case int(0):
            return "zero"
        case str():
            return value.upper()
        case int():
            return str(value + 1)
        case _:
            return str(len(value))


def rest(value: int | str | None) -> str:
    match value:
        case int(0):
            return "zero"
        case str():
            return value
        case None:
            return "none"
        case _:
            return str(value + 1)


print(word("a"), word("b"), word(0), word(4), word([1, 2]))
print(rest(0), rest(3), rest("x"), rest(None))


def by_if(value: int | str | None) -> int:
    if isinstance(value, str):
        return len(value)
    elif value is None:
        return -1
    else:
        return value + 1


def three(value: int | str | list[int] | None) -> float:
    if isinstance(value, str):
        return 0.5
    if value is None:
        return 1.5
    if isinstance(value, int):
        return value * 2.5
    return value[0] * 1.5


print(by_if("abc"), by_if(None), by_if(4), three("a"), three(None), three(3), three([5]))
