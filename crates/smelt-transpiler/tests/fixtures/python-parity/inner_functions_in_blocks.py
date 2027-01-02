"""Inner functions that are defined in a block and called by an earlier one."""


def outer(limit: int) -> list[int]:
    found: list[int] = []

    def run(value: int) -> int:
        return step(value) + 1

    for n in range(limit):

        def step(value: int) -> int:
            return value * n

        found.append(run(10))
    return found


print(outer(3))


def chosen(loud: bool) -> str:
    def run() -> str:
        return step("word")

    try:
        return run()
    except NameError as error:
        print("NameError:", error)
    if loud:

        def step(text: str, mark: str = "!") -> str:
            return text.upper() + mark

        return run()
    try:
        return run()
    except NameError as error:
        return f"NameError: {error}"


print(chosen(True))
print(chosen(False))


def kept() -> list[int]:
    calls = []

    def every() -> list[int]:
        return [call() for call in calls] + [number()]

    for n in (1, 2, 3):

        def number() -> int:
            return n * 10

        calls.append(number)
    return every()


print(kept())
