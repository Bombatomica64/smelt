def show(value: int | set[int] | list[int]) -> None:
    print(value)


def pick(value: dict[str, int] | dict[int, str]) -> None:
    print(value)


show({1})
show([2])
pick({"a": 1})
pick({1: "a"})


def main() -> None:
    values: list[int] | dict[str, list[int]] | None = {}
    print(values)
    values = []
    print(values)
    values = {"a": []}
    print(values)
    names: str | list[tuple[str, int]] = [("a", 1)]
    print(names)
    mixed: list[int] | list[str] = ["a"]
    print(mixed)
    nested: dict[str, int | list[int] | dict[str, int]] = {
        "a": 1,
        "b": [],
        "c": {},
        "d": {"e": 1},
    }
    print(nested)


main()
