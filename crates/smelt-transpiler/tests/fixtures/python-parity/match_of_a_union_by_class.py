type Plain = None | bool | int | float | str | list[int]


def kind(value: Plain) -> str:
    match value:
        case None:
            return "none"
        case bool():
            return "bool"
        case int():
            return f"int {value + 1}"
        case float():
            return f"float {value / 2}"
        case _:
            return "other"


print(kind(1), kind(1.5), kind(True), kind("x"))


def rest(value: int | str | list[int] | dict[str, int]) -> int:
    match value:
        case int() if value > 5:
            return 5
        case str():
            return len(value)
        case list():
            return value[0]
        case int():
            return value
        case _:
            return value["a"]


print(rest(9), rest(2), rest("abc"), rest([4]), rest({"a": 7}))
