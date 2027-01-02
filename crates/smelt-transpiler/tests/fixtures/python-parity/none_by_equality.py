def size(step: int | None) -> int:
    if step == None:  # noqa: E711
        return 0
    return step + 1


print(size(None), size(2))


class Odd:
    def __init__(self, tag: int) -> None:
        self.tag = tag

    def __eq__(self, other: object) -> bool:
        return True


def tag(value: Odd | None) -> int:
    if value != None:  # noqa: E711
        return value.tag
    return -1


def either(value: int | str | None) -> str:
    return "none" if None == value else str(value)  # noqa: E711


print(tag(None), tag(Odd(3)), either(None), either(1), either("x"))
